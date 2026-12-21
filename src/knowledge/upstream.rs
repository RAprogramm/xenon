// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The upstream research the learn command writes.
//!
//! Every run reads the official sources — the peonist-ai account on
//! Hugging Face and the NPU documentation page — and compares the result
//! with what the base already knows. New entries go to the strong enabled
//! chat model, which classifies them: the category, the purpose, and what
//! they change against the current fleet. The facts and the analysis land
//! in `upstream.md` with the timestamps of every update, and the machine
//! state in `upstream.json`. The official site is read into the same base
//! as `site.md` — patch notes, system requirements, measured numbers. The
//! `xenon update` table names what every new model is for, and the MCP
//! `docs` tool reads the same files.

use std::fs::{create_dir_all, read_to_string, write};

use chrono::DateTime;
use serde::{Deserialize, Serialize};

use crate::{
    cli::output::warn,
    config::Config,
    error::AppResult,
    http::{client_with_timeout, get},
    registry::upstream::{
        NPU_REPO_PREFIX, UpstreamNpu, account_repos, fetch_npu, fetch_site, repo_card, repo_gib
    },
    server::server_answers
};

/// How long the upstream facts stay fresh, like the whole base.
const UPSTREAM_TTL_SECS: u64 = 24 * 60 * 60;

/// How long the analyst may think; the big model is slow on a cold cache.
const ANALYST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// The file the machine state lives in.
const STATE_FILE: &str = "upstream.json";

/// The file the readable research lives in.
const RESEARCH_FILE: &str = "upstream.md";

/// The file the official site copy lives in.
const SITE_FILE: &str = "site.md";

/// One model the upstream serves, with what we learned about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpstreamEntry {
    /// The name a request's `model` field carries.
    pub name:        String,
    /// The weights repository on Hugging Face.
    pub repository:  String,
    /// The disk size of the model's files, in GiB.
    pub gib:         f64,
    /// Whether the static catalog knew the model before this run.
    pub known:       bool,
    /// The task group the analyst put the model in.
    pub category:    String,
    /// One sentence on what the model is for.
    pub purpose:     String,
    /// One sentence on what the model changes against the current fleet.
    pub difference:  String,
    /// The model card the repository publishes, kept verbatim; empty when
    /// the repository carries none.
    #[serde(default)]
    pub card:        String,
    /// When the entry was first seen, in seconds since the epoch.
    pub first_seen:  u64,
    /// When the analysis was last written, in seconds since the epoch.
    pub analyzed_at: u64
}

/// The upstream state the last learn run stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct UpstreamBase {
    /// When the base was last refreshed, in seconds since the epoch.
    pub fetched_at: u64,
    /// Every model the upstream serves.
    pub entries:    Vec<UpstreamEntry>
}

/// One classification the analyst model returned.
#[derive(Debug, Clone, Deserialize)]
struct AnalystEntry {
    name:       String,
    category:   String,
    purpose:    String,
    difference: String
}

/// The hook a caller names the running step on while the research reads.
///
/// The caller — the update spinner — turns its line to the element the
/// research parses right now: the NPU table, a repository, a model card,
/// the official site. `None` keeps the run silent.
pub type Step<'a> = &'a (dyn Fn(&str) + Send + Sync);

/// Name the running step on the caller's hook, when it brought one.
fn say(step: Option<Step<'_>>, message: &str) {
    if let Some(step) = step {
        step(message);
    }
}

/// What one upstream refresh did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshReport {
    /// How many models the upstream serves now.
    pub fetched:  usize,
    /// The names that appeared since the last run.
    pub new:      Vec<String>,
    /// Whether the analyst wrote the classifications.
    pub analyzed: bool
}

/// The path of the machine state file.
fn state_path() -> std::path::PathBuf {
    super::knowledge_dir().join(STATE_FILE)
}

/// The stored upstream state, empty when the machine was never learned.
#[must_use]
pub fn base() -> UpstreamBase {
    read_to_string(state_path())
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
}

/// Whether the upstream facts are older than the freshness window.
#[must_use]
pub fn is_stale(now: u64) -> bool {
    let stored = base();
    stored.fetched_at == 0 || now.saturating_sub(stored.fetched_at) > UPSTREAM_TTL_SECS
}

/// Whether the configuration keeps the upstream research on.
///
/// The `LEARN_UPSTREAM` setting answers: `off`, `false`, and `0` disable
/// the step, everything else keeps it.
#[must_use]
pub fn enabled(config: &Config) -> bool {
    !matches!(
        config
            .get_string("LEARN_UPSTREAM", "LEARN_UPSTREAM", "on")
            .to_lowercase()
            .as_str(),
        "off" | "false" | "0"
    )
}

/// Refresh the upstream research: read the official sources, diff against
/// the stored state, and let the strong enabled chat model classify what
/// appeared.
///
/// The server being off is not an error: the raw facts are stored, the
/// classifications stay empty, and the next run with the server up fills
/// them in.
///
/// # Arguments
///
/// * `config` — the loaded configuration; the port, the key, and the
///   `LEARN_ANALYST` override of the analyst model.
/// * `now` — the current time in seconds since the epoch.
/// * `step` — the hook that names the element the research parses right now,
///   when the caller brings one.
///
/// # Errors
///
/// Returns an error when the official sources cannot be read or the
/// state files cannot be written.
pub async fn refresh(
    config: &Config,
    now: u64,
    step: Option<Step<'_>>
) -> AppResult<RefreshReport> {
    let client = client_with_timeout(super::page_timeout())?;
    say(step, "Reading the NPU documentation table...");
    let live = fetch_npu(&client).await?;
    let previous = base();
    let (mut entries, mut fresh_names) = merge(&previous, &live, now);
    let added = fold_account(&client, &mut entries, &previous, now, step).await;
    fresh_names.extend(added);
    say(step, "Reading the model cards...");
    enrich_cards(&client, &mut entries, step).await;
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let analyzed = if fresh_names.is_empty() {
        false
    } else {
        say(step, "Classifying the new models...");
        analyze(config, &mut entries, &fresh_names, now).await
    };
    let stored = UpstreamBase {
        fetched_at: now,
        entries:    entries.clone()
    };
    create_dir_all(super::knowledge_dir())?;
    say(step, "Writing the research files...");
    write(
        state_path(),
        serde_json::to_string_pretty(&stored)?.as_bytes()
    )?;
    write(super::knowledge_dir().join(RESEARCH_FILE), render(&stored))?;
    add_page(RESEARCH_FILE, "Upstream models");
    say(step, "Reading the official site...");
    store_site(&client, step).await;
    Ok(RefreshReport {
        fetched: entries.len(),
        new: fresh_names,
        analyzed
    })
}

/// Store the official site copy in the knowledge base, so the machine
/// answers the patch notes, the requirements, and the measured numbers
/// without the internet.
///
/// The site not answering is not an error: the refresh keeps whatever
/// research it already collected, and the stored copy stays.
async fn store_site(client: &reqwest::Client, step: Option<Step<'_>>) {
    say(step, "Reading the official site page...");
    match fetch_site(client).await {
        Ok(text) if !text.trim().is_empty() => {
            if write(super::knowledge_dir().join(SITE_FILE), text.as_bytes()).is_ok() {
                add_page(SITE_FILE, "Official site");
            } else {
                warn("The official site copy did not reach the knowledge base.");
            }
        }
        Ok(_) => warn("The official site page came back empty — the stored copy stays."),
        Err(error) => {
            warn(&format!(
                "The official site did not answer: {error} — the stored copy stays."
            ));
        }
    }
}

/// Fold the account repositories the NPU read does not cover into the
/// entries: the big chat models with their size and their model card.
///
/// A repository the base already stores keeps its size, its card, and its
/// analysis — only the names that are new cost a read. The names that
/// appeared come back for the report.
async fn fold_account(
    client: &reqwest::Client,
    entries: &mut Vec<UpstreamEntry>,
    previous: &UpstreamBase,
    now: u64,
    step: Option<Step<'_>>
) -> Vec<String> {
    say(step, "Reading the account repository list...");
    let Ok(repos) = account_repos(client).await else {
        return Vec::new();
    };
    let mut added = Vec::new();
    for repo in uncovered(&repos, entries) {
        if let Some(entry) = previous.entries.iter().find(|entry| entry.name == repo) {
            entries.push(entry.clone());
            continue;
        }
        say(step, &format!("Reading the size of {repo}..."));
        let gib = repo_gib(client, &format!("peonist-ai/{repo}"))
            .await
            .unwrap_or(0.0);
        added.push(repo.clone());
        entries.push(UpstreamEntry {
            name: repo.clone(),
            repository: format!("peonist-ai/{repo}"),
            gib,
            known: false,
            category: String::new(),
            purpose: String::new(),
            difference: String::new(),
            card: String::new(),
            first_seen: now,
            analyzed_at: 0
        });
    }
    added
}

/// Give every entry the model card its repository publishes, when it has
/// none yet — the NPU read stores names and sizes only, and the cards fill
/// in here for all of them, big and small.
async fn enrich_cards(
    client: &reqwest::Client,
    entries: &mut [UpstreamEntry],
    step: Option<Step<'_>>
) {
    for entry in entries.iter_mut() {
        if !entry.card.is_empty() || entry.repository.is_empty() {
            continue;
        }
        say(step, &format!("Reading the card of {}...", entry.name));
        entry.card = repo_card(client, &entry.repository)
            .await
            .unwrap_or_default();
    }
}

/// The account repositories the entries do not already cover, by the name
/// an entry carries.
///
/// An NPU repository answers as its bare name (`halogen-npu-d1-2b` is the
/// entry `d1-2b`), so the NPU read and this fold never overlap.
fn uncovered(repos: &[String], entries: &[UpstreamEntry]) -> Vec<String> {
    repos
        .iter()
        .filter_map(|repo| repo.strip_prefix("peonist-ai/"))
        .filter(|short| {
            let bare = short.strip_prefix(NPU_REPO_PREFIX).unwrap_or(short);
            !entries
                .iter()
                .any(|entry| entry.name == *short || entry.name == bare)
        })
        .map(str::to_string)
        .collect()
}

/// Refresh the stored research when the settings keep it on and the facts
/// are older than the freshness window.
///
/// The `None` answer means nothing ran: the research is off, or the stored
/// facts are fresh. The callers that report the run themselves keep their
/// own gating; the silent callers — the update table — use this one.
///
/// # Errors
///
/// Returns an error when the official sources cannot be read or the state
/// files cannot be written.
pub async fn refresh_if_stale(
    config: &Config,
    now: u64,
    step: Option<Step<'_>>
) -> AppResult<Option<RefreshReport>> {
    if !enabled(config) || !is_stale(now) {
        return Ok(None);
    }
    Ok(Some(refresh(config, now, step).await?))
}

/// Fold the live read into the stored base, keeping what was learned.
///
/// An entry the upstream still serves keeps its first-seen stamp and its
/// analysis; a fresh one enters with the current time and empty facts.
/// The names that appeared since the last run come back for the report.
fn merge(
    previous: &UpstreamBase,
    live: &[UpstreamNpu],
    now: u64
) -> (Vec<UpstreamEntry>, Vec<String>) {
    let mut entries = Vec::with_capacity(live.len());
    let mut fresh_names = Vec::new();
    for model in live {
        if let Some(entry) = previous
            .entries
            .iter()
            .find(|entry| entry.name == model.name)
        {
            entries.push(UpstreamEntry {
                gib: model.gib,
                known: model.known,
                ..entry.clone()
            });
        } else {
            fresh_names.push(model.name.clone());
            entries.push(UpstreamEntry {
                name:        model.name.clone(),
                repository:  format!("peonist-ai/{}", model.repository),
                gib:         model.gib,
                known:       model.known,
                category:    String::new(),
                purpose:     String::new(),
                difference:  String::new(),
                card:        String::new(),
                first_seen:  now,
                analyzed_at: 0
            });
        }
    }
    (entries, fresh_names)
}

/// Ask the strong enabled chat model to classify the upstream entries.
///
/// A refusal or an unreadable answer is not an error: the run stores the
/// raw facts, and the entries stay without classifications.
async fn analyze(
    config: &Config,
    entries: &mut [UpstreamEntry],
    fresh_names: &[String],
    now: u64
) -> bool {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    if !server_answers(port, &api_key)
        .await
        .is_ok_and(|answers| answers)
    {
        warn("The server is off — the new upstream models are stored without classifications.");
        return false;
    }
    let analyst = config
        .get_string("LEARN_ANALYST", "LEARN_ANALYST", "")
        .trim()
        .to_string();
    let answer = match ask_analyst(port, &api_key, &analyst, entries).await {
        Ok(text) => text,
        Err(error) => {
            warn(&format!("The analyst did not answer: {error}"));
            return false;
        }
    };
    let classes = parse_analyst(&answer);
    if classes.is_empty() {
        warn("The analyst answer carried no classifications.");
        return false;
    }
    let fresh: Vec<&str> = fresh_names.iter().map(String::as_str).collect();
    for entry in entries.iter_mut() {
        let Some(class) = classes.iter().find(|class| class.name == entry.name) else {
            continue;
        };
        let unchanged = !entry.category.is_empty() && !fresh.contains(&entry.name.as_str());
        if unchanged {
            continue;
        }
        entry.category = class.category.trim().to_lowercase();
        entry.purpose = class.purpose.trim().to_string();
        if fresh.contains(&entry.name.as_str()) {
            entry.difference = class.difference.trim().to_string();
        }
        entry.analyzed_at = now;
    }
    true
}

/// Send the classification request to the chat model the server serves.
///
/// An empty `analyst` takes the first non-speech model the server lists —
/// the one that is enabled right now.
async fn ask_analyst(
    port: u16,
    api_key: &str,
    analyst: &str,
    entries: &[UpstreamEntry]
) -> AppResult<String> {
    let model = if analyst.is_empty() {
        listed_chat_model(port, api_key).await
    } else {
        analyst.to_string()
    };
    let client = client_with_timeout(ANALYST_TIMEOUT)?;
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
    let body = serde_json::json!({
        "model": model,
        "messages": [
            {"role": "system", "content": analyst_system()},
            {"role": "user", "content": analyst_task(entries)}
        ],
        "max_tokens": 4096,
        "chat_template_kwargs": {"enable_thinking": false}
    });
    let mut request = client.post(&url).json(&body);
    if !api_key.is_empty() {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }
    let response = request.send().await?;
    let payload: serde_json::Value = response.error_for_status()?.json().await?;
    Ok(payload
        .pointer("/choices/0/message/content")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string())
}

/// The first non-speech model the server lists, empty when none answers.
async fn listed_chat_model(port: u16, api_key: &str) -> String {
    let Ok(client) = client_with_timeout(std::time::Duration::from_secs(10)) else {
        return String::new();
    };
    let Ok(response) = get(
        &client,
        &format!("http://127.0.0.1:{port}/v1/models"),
        api_key
    )
    .await
    else {
        return String::new();
    };
    let Ok(payload) = response.json::<serde_json::Value>().await else {
        return String::new();
    };
    payload
        .get("data")
        .and_then(serde_json::Value::as_array)
        .and_then(|models| {
            models
                .iter()
                .filter_map(|model| model.get("id").and_then(serde_json::Value::as_str))
                .map(String::from)
                .find(|id| !speech_model(id))
        })
        .unwrap_or_default()
}

/// Whether the id names a speech model instead of a chat one.
fn speech_model(id: &str) -> bool {
    id.contains("asr") || id.contains("tts")
}

/// The system side of the analyst request.
fn analyst_system() -> String {
    "You are the model analyst of a local inference machine. You classify models \
     by their name, family, and size, and compare them with the fleet that already \
     runs. You answer with a JSON array only — no prose, no code fences."
        .to_string()
}

/// The task side of the analyst request: the upstream list and the fleet.
fn analyst_task(entries: &[UpstreamEntry]) -> String {
    let upstream: Vec<String> = entries
        .iter()
        .map(|entry| {
            format!(
                "- {} — {:.1} GiB — {}",
                entry.name,
                entry.gib,
                if entry.known { "known" } else { "NEW" }
            )
        })
        .collect();
    let fleet: Vec<String> = fleet_models::catalog::FLEET
        .iter()
        .map(|entry| {
            format!(
                "- {} ({}): {}",
                entry.model,
                entry.task_name(),
                entry.description
            )
        })
        .collect();
    format!(
        "The upstream account serves these models on the NPU:\n{}\n\n\
         The current fleet serves these tasks:\n{}\n\n\
         For every upstream model return category and purpose. For the models \
         marked NEW also return difference: what it changes against the current \
         fleet, naming the model it would replace or complement, or write \
         unknown when the facts do not tell. Categories: chat, decide, embed, \
         rerank, moderate, image, transcribe, speak, vision, ocr, audio, \
         generate, other.\n\
         Answer with a JSON array only:\n\
         [{{\"name\":\"...\",\"category\":\"...\",\"purpose\":\"...\",\"difference\":\"...\"}}]",
        upstream.join("\n"),
        fleet.join("\n")
    )
}

/// Pull the JSON array out of the analyst answer, fences and prose aside.
fn parse_analyst(answer: &str) -> Vec<AnalystEntry> {
    let Some(start) = answer.find('[') else {
        return Vec::new();
    };
    let Some(end) = answer.rfind(']') else {
        return Vec::new();
    };
    if end < start {
        return Vec::new();
    }
    serde_json::from_str(&answer[start..=end]).unwrap_or_default()
}

/// Fold the analyst classifications into the entries, for the tests.
#[cfg(test)]
fn apply_classes(entries: &mut [UpstreamEntry], classes: &[AnalystEntry], now: u64) {
    for entry in entries.iter_mut() {
        let Some(class) = classes.iter().find(|class| class.name == entry.name) else {
            continue;
        };
        entry.category = class.category.trim().to_lowercase();
        entry.purpose = class.purpose.trim().to_string();
        entry.difference = class.difference.trim().to_string();
        entry.analyzed_at = now;
    }
}

/// Append a knowledge page to the manifest, so the docs tool serves it.
fn add_page(file: &str, title: &str) {
    let mut manifest = super::manifest();
    if manifest.pages.iter().any(|page| page.file == file) {
        return;
    }
    manifest.pages.push(super::Page {
        title:  title.to_string(),
        url:    String::new(),
        file:   file.to_string(),
        sha256: String::new()
    });
    if write(
        super::manifest_path(),
        serde_json::to_string_pretty(&manifest)
            .unwrap_or_default()
            .as_bytes()
    )
    .is_err()
    {
        warn("The knowledge page did not reach the manifest.");
    }
}

/// The readable research: every entry with its facts and timestamps.
fn render(base: &UpstreamBase) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    let _ = writeln!(
        text,
        "# Upstream — peonist-ai on Hugging Face\n\nFetched: {} ({})\n\nThe categories and purposes the analyst model wrote; the difference \
         notes compare against the fleet that ran when the entry appeared.\n",
        stamp(base.fetched_at),
        base.fetched_at
    );
    for entry in &base.entries {
        let state = if entry.known { "known" } else { "NEW" };
        let _ = writeln!(text, "\n## {} — {state}\n", entry.name);
        let _ = writeln!(text, "- repository: {}", entry.repository);
        let _ = writeln!(text, "- size: {:.1} GiB", entry.gib);
        if !entry.category.is_empty() {
            let _ = writeln!(text, "- category: {}", entry.category);
        }
        if !entry.purpose.is_empty() {
            let _ = writeln!(text, "- purpose: {}", entry.purpose);
        }
        if !entry.difference.is_empty() {
            let _ = writeln!(text, "- difference: {}", entry.difference);
        }
        if !entry.card.is_empty() {
            let _ = write!(text, "\n{}\n", entry.card.trim_end());
        }
        let _ = writeln!(
            text,
            "- first seen: {} ({})",
            stamp(entry.first_seen),
            entry.first_seen
        );
        if entry.analyzed_at > 0 {
            let _ = writeln!(
                text,
                "- analysis updated: {} ({})",
                stamp(entry.analyzed_at),
                entry.analyzed_at
            );
        }
    }
    text
}

/// The seconds since the epoch, as a readable stamp.
fn stamp(secs: u64) -> String {
    let seconds = i64::try_from(secs).unwrap_or(0);
    DateTime::from_timestamp(seconds, 0).map_or_else(
        || "unknown".to_string(),
        |moment| moment.format("%Y-%m-%d %H:%M UTC").to_string()
    )
}

/// The one-line note the update table shows for an unknown model.
#[must_use]
pub fn note(name: &str) -> Option<String> {
    let entry = base()
        .entries
        .into_iter()
        .find(|entry| entry.name == name)?;
    let category = if entry.category.is_empty() {
        "unclassified".to_string()
    } else {
        entry.category
    };
    let purpose = if entry.purpose.is_empty() {
        "run `xenon learn` with the server up to classify it".to_string()
    } else {
        entry.purpose
    };
    Some(format!("{category} — {purpose}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn npu(name: &str, gib: f64, known: bool) -> UpstreamNpu {
        UpstreamNpu {
            name: name.to_string(),
            repository: format!("halogen-npu-{name}"),
            gib,
            known
        }
    }

    #[test]
    fn the_merge_keeps_first_seen_and_analysis() {
        let previous = UpstreamBase {
            fetched_at: 100,
            entries:    vec![UpstreamEntry {
                name:        "decider-0.8b".to_string(),
                repository:  "peonist-ai/halogen-npu-decider-0.8b".to_string(),
                gib:         0.9,
                known:       true,
                category:    "decide".to_string(),
                purpose:     "routes tasks".to_string(),
                difference:  String::new(),
                card:        String::new(),
                first_seen:  100,
                analyzed_at: 100
            }]
        };
        let live = vec![npu("decider-0.8b", 1.1, true), npu("d1-2b", 2.0, false)];
        let (entries, fresh) = merge(&previous, &live, 200);
        assert_eq!(fresh, vec!["d1-2b".to_string()]);
        let kept = entries
            .iter()
            .find(|entry| entry.name == "decider-0.8b")
            .unwrap();
        assert_eq!(kept.first_seen, 100);
        assert_eq!(kept.purpose, "routes tasks");
        assert_eq!(kept.gib, 1.1);
        let added = entries.iter().find(|entry| entry.name == "d1-2b").unwrap();
        assert_eq!(added.first_seen, 200);
        assert_eq!(added.category, "");
        assert_eq!(added.repository, "peonist-ai/halogen-npu-d1-2b");
    }

    #[test]
    fn the_analyst_output_parses_with_fences_and_noise() {
        let answer = "Here you go:\n```json\n\
                      [{\"name\":\"d1-2b\",\"category\":\"vision\",\
                      \"purpose\":\"sees images\",\"difference\":\"new eyes\"}]\n\
                      ```\nThat is all.";
        let classes = parse_analyst(answer);
        assert_eq!(classes.len(), 1);
        assert_eq!(classes[0].category, "vision");
    }

    #[test]
    fn the_analyst_output_that_is_not_json_parses_empty() {
        assert!(parse_analyst("no array here").is_empty());
        assert!(parse_analyst("[broken").is_empty());
        assert!(parse_analyst("] reversed [").is_empty());
    }

    #[test]
    fn the_classes_land_in_the_entries() {
        let mut entries = vec![UpstreamEntry {
            name:        "lfm3-audio-2b".to_string(),
            repository:  "peonist-ai/halogen-npu-lfm3-audio-2b".to_string(),
            gib:         2.1,
            known:       false,
            category:    String::new(),
            purpose:     String::new(),
            difference:  String::new(),
            card:        String::new(),
            first_seen:  10,
            analyzed_at: 0
        }];
        let classes = vec![AnalystEntry {
            name:       "lfm3-audio-2b".to_string(),
            category:   " Audio ".to_string(),
            purpose:    " hears speech ".to_string(),
            difference: " complements qwen3-asr ".to_string()
        }];
        apply_classes(&mut entries, &classes, 20);
        assert_eq!(entries[0].category, "audio");
        assert_eq!(entries[0].purpose, "hears speech");
        assert_eq!(entries[0].difference, "complements qwen3-asr");
        assert_eq!(entries[0].analyzed_at, 20);
    }

    #[test]
    fn the_research_file_carries_the_facts_and_stamps() {
        let base = UpstreamBase {
            fetched_at: 1_767_225_600,
            entries:    vec![UpstreamEntry {
                name:        "d1-2b".to_string(),
                repository:  "peonist-ai/halogen-npu-d1-2b".to_string(),
                gib:         1.9,
                known:       false,
                category:    "vision".to_string(),
                purpose:     "sees images".to_string(),
                difference:  "no current model sees".to_string(),
                card:        "# Halogen NPU D1\n\nSees images.".to_string(),
                first_seen:  1_767_225_600,
                analyzed_at: 1_767_225_600
            }]
        };
        let text = render(&base);
        assert!(text.contains("# Upstream — peonist-ai on Hugging Face"));
        assert!(text.contains("Fetched: "));
        assert!(text.contains("## d1-2b — NEW"));
        assert!(text.contains("- category: vision"));
        assert!(text.contains("- difference: no current model sees"));
        assert!(text.contains("- analysis updated: "));
        assert!(
            text.contains("Sees images."),
            "the model card rides the research file: {text}"
        );
    }

    fn bare_entry(name: &str) -> UpstreamEntry {
        UpstreamEntry {
            name:        name.to_string(),
            repository:  format!("peonist-ai/{name}"),
            gib:         1.9,
            known:       false,
            category:    String::new(),
            purpose:     String::new(),
            difference:  String::new(),
            card:        String::new(),
            first_seen:  0,
            analyzed_at: 0
        }
    }

    #[test]
    fn the_uncovered_filter_sees_past_the_npu_prefix() {
        let entries = vec![bare_entry("d1-2b"), bare_entry("halogen-spotter-0.6b")];
        let repos = vec![
            "peonist-ai/halogen-npu-d1-2b".to_string(),
            "peonist-ai/halogen-spotter-0.6b".to_string(),
            "peonist-ai/halogen-qwen3.8-27b-ht4".to_string(),
        ];
        let uncovered = uncovered(&repos, &entries);
        assert_eq!(uncovered, vec!["halogen-qwen3.8-27b-ht4".to_string()]);
    }

    #[test]
    fn a_stored_base_without_cards_still_loads() {
        let stored = r#"{"fetched_at":100,"entries":[{"name":"d1-2b","repository":"peonist-ai/halogen-npu-d1-2b","gib":1.9,"known":false,"category":"vision","purpose":"sees","difference":"","first_seen":100,"analyzed_at":100}]}"#;
        let base: UpstreamBase = serde_json::from_str(stored).expect("the old shape loads");
        assert_eq!(base.entries[0].card, "");
    }

    fn config_with(upstream: Option<bool>) -> Config {
        Config {
            learn_upstream: upstream,
            ..Config::default()
        }
    }

    #[test]
    fn the_enabled_flag_reads_the_setting() {
        assert!(!enabled(&config_with(Some(false))));
        assert!(enabled(&config_with(Some(true))));
        assert!(enabled(&config_with(None)));
    }

    #[tokio::test]
    async fn the_stale_refresh_stays_off_when_the_research_is_disabled() {
        let report = refresh_if_stale(&config_with(Some(false)), u64::MAX, None)
            .await
            .expect("a disabled research never fails");
        assert!(report.is_none(), "a disabled research reads nothing");
    }
}
