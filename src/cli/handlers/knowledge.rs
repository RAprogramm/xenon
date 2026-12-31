// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The knowledge base command: learn the server's official documentation.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::{
    cli::output::{info, ok, warn},
    config::Config,
    error::AppResult,
    knowledge
};

/// Refresh the local knowledge base from the official agent map.
///
/// A fresh base is kept unless `force` is set; the report names the pages
/// stored and the ones that failed. The upstream research runs beside the
/// pages: the official peonist-ai catalog is read, the new entries are
/// classified by the strong enabled chat model, and everything lands in
/// the knowledge files with timestamps.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `force` — re-fetch every page even when the base is fresh.
///
/// # Errors
///
/// Returns an error when the agent map cannot be read.
pub async fn run(config: &Config, force: bool) -> AppResult<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    if !force && knowledge::is_fresh(now) {
        let manifest = knowledge::manifest();
        ok(&format!(
            "The knowledge base is fresh: {} pages. Re-learn: `xenon learn --force`.",
            manifest.pages.len()
        ));
    } else {
        let stored = knowledge::refresh(now, force).await?;
        ok(&format!(
            "Learned {} pages into {}.",
            stored.len(),
            crate::paths::cache_dir().join("knowledge").display()
        ));
        for page in &stored {
            info(&format!("  {} — {}", page.title, page.file));
        }
    }
    learn_upstream(config, now, force).await;
    learn_community(config);
    Ok(())
}

/// Distil the cards of the added models into the base, unless there are none.
///
/// A failure warns and lets the run finish: the pages already stored stay.
fn learn_community(config: &Config) {
    match knowledge::community::collect(config) {
        Ok(pages) if pages.is_empty() => {}
        Ok(pages) => {
            ok(&format!(
                "The community cards are digested: {} added model(s).",
                pages.len()
            ));
            for page in &pages {
                info(&format!("  {} — {}", page.title, page.file));
            }
        }
        Err(error) => warn(&format!("The community digests did not complete: {error}"))
    }
}

/// Refresh the upstream research, unless the configuration keeps it off.
///
/// A failure of the research is a warning, not an error: the pages the
/// run already stored stay.
async fn learn_upstream(config: &Config, now: u64, force: bool) {
    if !knowledge::upstream::enabled(config) {
        return;
    }
    if !force && !knowledge::upstream::is_stale(now) {
        let base = knowledge::upstream::base();
        ok(&format!(
            "The upstream research is fresh: {} models. Re-learn: `xenon learn --force`.",
            base.entries.len()
        ));
        return;
    }
    match knowledge::upstream::refresh(config, now, None).await {
        Ok(report) => {
            if report.new.is_empty() {
                ok(&format!(
                    "The upstream is read: {} models, nothing new.",
                    report.fetched
                ));
            } else if report.analyzed {
                ok(&format!(
                    "The upstream is read: {} models; new and classified: {}.",
                    report.fetched,
                    report.new.join(", ")
                ));
            } else {
                ok(&format!(
                    "The upstream is read: {} models; new: {} — stored raw, \
                     classification needs the server up.",
                    report.fetched,
                    report.new.join(", ")
                ));
            }
        }
        Err(error) => warn(&format!("The upstream research did not complete: {error}"))
    }
}
