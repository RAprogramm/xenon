// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The refresh run: the site, the account and the cards, then the question
//! to the analyst and the answer merged back into the models.

use std::fs::{create_dir_all, write};

use super::{
    entry::parse_analyst,
    state::{
        ANALYST_TIMEOUT, RefreshReport, Step, analyst_system, analyst_task, base, say, state_path
    }
};
use crate::{
    cli::output::warn,
    config::Config,
    error::AppResult,
    http::{chat_content, client_with_timeout, get},
    knowledge::{
        knowledge_dir, page_timeout,
        upstream::{
            RESEARCH_FILE, SITE_FILE, UpstreamBase, UpstreamEntry, add_page, render::render
        }
    },
    registry::upstream::{
        NPU_REPO_PREFIX, UpstreamNpu, account_repos, fetch_npu, fetch_site, repo_card, repo_gib
    },
    server::server_answers
};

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
    let client = client_with_timeout(page_timeout())?;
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
    create_dir_all(knowledge_dir())?;
    say(step, "Writing the research files...");
    write(
        state_path(),
        serde_json::to_string_pretty(&stored)?.as_bytes()
    )?;
    write(knowledge_dir().join(RESEARCH_FILE), render(&stored))?;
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
pub async fn store_site(client: &reqwest::Client, step: Option<Step<'_>>) {
    say(step, "Reading the official site page...");
    match fetch_site(client).await {
        Ok(text) if !text.trim().is_empty() => {
            if write(knowledge_dir().join(SITE_FILE), text.as_bytes()).is_ok() {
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
pub async fn fold_account(
    client: &reqwest::Client,
    entries: &mut Vec<UpstreamEntry>,
    previous: &UpstreamBase,
    now: u64,
    step: Option<Step<'_>>
) -> Vec<String> {
    say(step, "Reading the account repository list...");
    let Ok(repos) = account_repos(client, "peonist-ai").await else {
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
pub async fn enrich_cards(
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
pub fn uncovered(repos: &[String], entries: &[UpstreamEntry]) -> Vec<String> {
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

/// Fold the live read into the stored base, keeping what was learned.
///
/// An entry the upstream still serves keeps its first-seen stamp and its
/// analysis; a fresh one enters with the current time and empty facts.
/// The names that appeared since the last run come back for the report.
pub fn merge(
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
pub async fn analyze(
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
        .resolved_string("LEARN_ANALYST", "LEARN_ANALYST", "")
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
pub async fn ask_analyst(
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
    chat_content(request.send().await?).await
}

/// The first non-speech model the server lists, empty when none answers.
pub async fn listed_chat_model(port: u16, api_key: &str) -> String {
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
pub fn speech_model(id: &str) -> bool {
    id.contains("asr") || id.contains("tts")
}
