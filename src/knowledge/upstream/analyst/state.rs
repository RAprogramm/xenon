// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The state the analyst keeps: the report, the staleness of the list, and
//! the prompts it sends to the model.

use std::fs::read_to_string;

use super::refresh::refresh;
use crate::{
    config::Config,
    error::AppResult,
    knowledge::{
        knowledge_dir,
        upstream::{STATE_FILE, UPSTREAM_TTL_SECS, UpstreamBase, UpstreamEntry}
    }
};

/// How long the analyst may think; the big model is slow on a cold cache.
pub const ANALYST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// The hook a caller names the running step on while the research reads.
///
/// The caller — the update spinner — turns its line to the element the
/// research parses right now: the NPU table, a repository, a model card,
/// the official site. `None` keeps the run silent.
pub type Step<'a> = &'a (dyn Fn(&str) + Send + Sync);

/// Name the running step on the caller's hook, when it brought one.
pub fn say(step: Option<Step<'_>>, message: &str) {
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
pub fn state_path() -> std::path::PathBuf {
    knowledge_dir().join(STATE_FILE)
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
            .resolved_string("LEARN_UPSTREAM", "LEARN_UPSTREAM", "on")
            .to_lowercase()
            .as_str(),
        "off" | "false" | "0"
    )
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

/// The system side of the analyst request.
pub fn analyst_system() -> String {
    "You are the model analyst of a local inference machine. You classify models \
     by their name, family, and size, and compare them with the models that already \
     runs. You answer with a JSON array only — no prose, no code fences."
        .to_string()
}

/// The task side of the analyst request: the upstream list and the models.
pub fn analyst_task(entries: &[UpstreamEntry]) -> String {
    let upstream: Vec<String> = entries
        .iter()
        .map(|entry| {
            format!(
                "- {name} — {gib:.1} GiB — {status}",
                name = entry.name,
                gib = entry.gib,
                status = if entry.known { "known" } else { "NEW" }
            )
        })
        .collect();
    let models: Vec<String> = xenon_models::catalog::MODELS
        .iter()
        .map(|entry| {
            format!(
                "- {model} ({task}): {description}",
                model = entry.model,
                task = entry.task_name(),
                description = entry.description
            )
        })
        .collect();
    format!(
        "The upstream account serves these models on the NPU:\n{}\n\n\
         The models of this machine serve these tasks:\n{}\n\n\
         For every upstream model return category and purpose. For the models \
         marked NEW also return difference: what it changes against the models \
         that already run, naming the model it would replace or complement, or \
         write \
         unknown when the facts do not tell. Categories: chat, decide, embed, \
         rerank, moderate, image, transcribe, speak, vision, ocr, audio, \
         generate, other.\n\
         Answer with a JSON array only:\n\
         [{{\"name\":\"...\",\"category\":\"...\",\"purpose\":\"...\",\"difference\":\"...\"}}]",
        upstream.join("\n"),
        models.join("\n")
    )
}
