// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The update report: the table that states what the upstream has — the CLI,
//! the engine, the installed models, and the local upstream research.

use std::io::{Write, stdout};

use comfy_table::{Cell, Color, ContentArrangement, Table, presets};

use super::npu_rows::{npu_catalog_row, npu_model_rows};
use crate::{
    cli::{
        output::{hint, ok, scheme, warn},
        spinner::Spinner
    },
    config::Config,
    error::{AppError, AppResult},
    install::staleness,
    knowledge::upstream::{Step, refresh_if_stale},
    npu::configured_npu_ids,
    registry::{
        model_dir, model_state,
        upstream::{EngineUpdate, engine_versions, load_cache, needs_refresh_at, refresh}
    },
    server::status::text::update_checked_text,
    time::now_secs,
    weights::freshness_for
};

/// The dash a version cell carries when nothing answers it.
const UNKNOWN: &str = "—";

/// The four header cells of the update table.
fn header() -> Vec<Cell> {
    ["COMPONENT", "CURRENT", "LATEST", "STATUS"]
        .iter()
        .map(|name| {
            Cell::new(name)
                .fg(Color::Cyan)
                .add_attribute(comfy_table::Attribute::Bold)
        })
        .collect()
}

/// The two version cells of a row, dimmed the way a version cell reads.
fn version_cells(current: &str, latest: &str) -> (Cell, Cell) {
    (
        Cell::new(current).fg(Color::DarkGrey),
        Cell::new(latest).fg(Color::DarkGrey)
    )
}

/// Check the CLI itself, the engine, the installed models, and the NPU
/// sidecars for updates.
///
/// The upstream registry cache is refreshed; the report reads it and states
/// what is new. Every model that sits on disk is listed with its verdict —
/// current, or changed upstream — and the NPU models the configuration
/// names are listed with their disk state. Models that are not installed
/// are not listed: the command reports the machine, not the catalog.
/// Nothing is downloaded or replaced. The local upstream research refreshes
/// here when its facts grew stale, so the notes the table shows are current.
///
/// # Errors
///
/// Returns an error when the registry cannot be reached.
pub async fn update(config: &Config) -> AppResult<()> {
    let colors = scheme();
    {
        let mut out = stdout().lock();
        let _ = writeln!(
            out,
            "{}",
            colors.colorize("light_blue", "Update — what the upstream has")
        );
    }
    let installed: Vec<crate::registry::models::ModelKey> = crate::registry::MODEL_KEYS
        .iter()
        .copied()
        .filter(|key| model_state(*key, config).on_disk())
        .collect();
    let npu_ids = configured_npu_ids(config);
    let spin = Spinner::stepped(
        "Refreshing the registry...",
        (installed.len() + 3 + npu_ids.len()) as u64
    );
    let registry = refresh().await?;
    spin.advance();
    spin.stage("Reading the machine state...");
    spin.advance();
    spin.stage("Updating the upstream research...");
    let step = |message: &str| spin.stage(message);
    refresh_upstream_research(config, Some(&step)).await;
    spin.advance();
    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(header());
    let (cli_status, cli_color) = staleness().map_or_else(
        || ("up to date".to_string(), Color::Green),
        |reason| (reason, Color::Yellow)
    );
    table.add_row(vec![
        Cell::new("CLI").fg(Color::White),
        Cell::new(env!("CARGO_PKG_VERSION")).fg(Color::White),
        Cell::new(UNKNOWN).fg(Color::DarkGrey),
        Cell::new(cli_status).fg(cli_color),
    ]);
    let versions = engine_versions(config);
    let (engine_current, engine_latest) = version_cells(
        versions.current.as_deref().unwrap_or(UNKNOWN),
        versions.latest.as_deref().unwrap_or(UNKNOWN)
    );
    let (engine_status, engine_color) = match versions.verdict() {
        EngineUpdate::Current => ("up to date".to_string(), Color::Green),
        EngineUpdate::Available(_) => ("update available".to_string(), Color::Yellow),
        EngineUpdate::Ahead(text) => (text, Color::Green),
        EngineUpdate::NotChecked => ("not checked".to_string(), Color::DarkGrey)
    };
    table.add_row(vec![
        Cell::new("Halogen Flash").fg(Color::White),
        engine_current,
        engine_latest,
        Cell::new(engine_status).fg(engine_color),
    ]);
    for (key, state, color) in model_rows(config, installed, &spin).await? {
        let (current, latest) = version_cells("installed", UNKNOWN);
        table.add_row(vec![
            Cell::new(key.to_string()).fg(Color::White),
            current,
            latest,
            Cell::new(state).fg(color),
        ]);
    }
    npu_model_rows(config, &mut table, &spin, &npu_ids).await;
    let (total, new, names, npu_color) = npu_catalog_row(&registry.npu);
    let (catalog_current, catalog_latest) = version_cells(&total, &new);
    table.add_row(vec![
        Cell::new("NPU catalog").fg(Color::White),
        catalog_current,
        catalog_latest,
        Cell::new(names).fg(npu_color),
    ]);
    drop(spin);
    {
        let mut out = stdout().lock();
        let _ = writeln!(out, "{table}");
        let _ = writeln!(out, "{}", colors.colorize("dim", &update_checked_text()));
    }
    let fresh = !needs_refresh_at(Some(registry.fetched_at), now_secs());
    if fresh {
        ok("The registry cache is fresh.");
    } else {
        warn(&stale_registry_warning(load_cache().is_some()));
    }
    hint("Next: apply what is new — `xenon upgrade`, or a scope — `xenon upgrade --engine --yes`");
    Ok(())
}

/// The warning the report ends on when the refresh stored no fresh answer:
/// what answered in its place, and the command that tries the upstream
/// again. `stored` tells the two answers apart — the catalog the last
/// successful refresh stored, or the snapshot built into this binary when
/// no refresh ever stored one.
#[must_use]
fn stale_registry_warning(stored: bool) -> String {
    if stored {
        "The upstream did not answer fully; the stored catalog filled the gaps. Run `xenon update` again later.".to_string()
    } else {
        "The upstream did not answer; the snapshot built into this binary answered instead. Run `xenon update` again later.".to_string()
    }
}

/// Check every installed model against the catalog, all checks running at
/// once, and step the bar forward as each one lands. The state is read
/// here, after the registry refresh, so the rows never argue with the
/// freshness the same table prints.
///
/// The rows come back in the order the models were given.
///
/// # Arguments
///
/// * `config` — the configuration the checkpoints come from.
/// * `installed` — the models on disk, in table order.
/// * `spin` — the guard the check names its stage on and steps forward.
///
/// # Errors
///
/// Returns an error when a check cannot run.
async fn model_rows(
    config: &Config,
    installed: Vec<crate::registry::models::ModelKey>,
    spin: &Spinner
) -> AppResult<
    Vec<(
        crate::registry::models::ModelKey,
        String,
        comfy_table::Color
    )>
> {
    use comfy_table::Color;
    spin.stage("Checking the model files...");
    let mut set = tokio::task::JoinSet::new();
    let mut rows: Vec<(
        usize,
        crate::registry::models::ModelKey,
        String,
        comfy_table::Color
    )> = Vec::new();
    for (index, key) in installed.into_iter().enumerate() {
        if model_state(key, config) == crate::registry::ModelState::Partial {
            rows.push((
                index,
                key,
                format!("partial — run `xenon model install {key}` to finish"),
                Color::Yellow
            ));
            spin.advance();
            continue;
        }
        let config = config.clone();
        set.spawn_blocking(move || {
            let freshness = freshness_for(&config, key, model_dir(key, &config).as_path());
            (index, key, freshness)
        });
    }
    while let Some(joined) = set.join_next().await {
        let (index, key, freshness) = joined.map_err(|error| AppError::Generic {
            message: format!("the model check was interrupted: {error}")
        })?;
        let freshness = freshness?;
        let (state, color) = match freshness.as_deref() {
            Some("changed") => ("changed upstream".to_string(), Color::Yellow),
            Some("current") => ("up to date".to_string(), Color::Green),
            _ => ("not checked".to_string(), Color::DarkGrey)
        };
        rows.push((index, key, state, color));
        spin.advance();
    }
    rows.sort_by_key(|(index, ..)| *index);
    Ok(rows
        .into_iter()
        .map(|(_, key, state, color)| (key, state, color))
        .collect())
}

/// Refresh the local upstream research when its facts grew stale.
///
/// The update table reads the research notes from the local copy, so the
/// copy refreshes before the row is built. A failed refresh is a warning:
/// the table still answers with the notes the last run stored. The step
/// hook, when the caller brings one, names the element being parsed.
async fn refresh_upstream_research(config: &Config, step: Option<Step<'_>>) {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    if let Err(error) = refresh_if_stale(config, now, step).await {
        warn(&format!(
            "The upstream research did not update: {error} — the stored notes stay."
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stored_answer_warning_never_claims_fresh() {
        let line = stale_registry_warning(true);
        assert!(line.contains("stored catalog"), "{line}");
        assert!(line.contains("xenon update"), "{line}");
        assert!(!line.contains("fresh"), "{line}");
    }

    #[test]
    fn the_snapshot_answer_warning_never_claims_fresh() {
        let line = stale_registry_warning(false);
        assert!(line.contains("built into this binary"), "{line}");
        assert!(line.contains("xenon update"), "{line}");
        assert!(!line.contains("fresh"), "{line}");
    }
}
