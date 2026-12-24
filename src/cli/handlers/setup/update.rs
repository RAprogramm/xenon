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
    dev::install::staleness,
    error::{AppError, AppResult},
    knowledge::upstream::{Step, refresh_if_stale},
    npu::configured_npu_ids,
    registry::{
        model_dir, model_state,
        upstream::{EngineUpdate, engine_update, refresh}
    },
    weights::freshness_for
};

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
        .set_header(vec![
            Cell::new("COMPONENT")
                .fg(Color::Cyan)
                .add_attribute(comfy_table::Attribute::Bold),
            Cell::new("STATUS")
                .fg(Color::Cyan)
                .add_attribute(comfy_table::Attribute::Bold),
        ]);
    let cli_cell = staleness().map_or_else(
        || Cell::new("up to date").fg(Color::Green),
        |reason| Cell::new(reason).fg(Color::Yellow)
    );
    table.add_row(vec![Cell::new("CLI").fg(Color::White), cli_cell]);
    let engine_row = match engine_update(config) {
        EngineUpdate::Current => Cell::new("up to date").fg(Color::Green),
        EngineUpdate::Available(verdict) => Cell::new(verdict).fg(Color::Yellow),
        EngineUpdate::NotChecked => {
            Cell::new("not checked — run `xenon update`").fg(Color::DarkGrey)
        }
    };
    table.add_row(vec![Cell::new("Engine").fg(Color::White), engine_row]);
    for (key, state, color) in model_rows(config, installed, &spin).await? {
        table.add_row(vec![
            Cell::new(key.to_string()).fg(Color::White),
            Cell::new(state).fg(color),
        ]);
    }
    npu_model_rows(config, &mut table, &spin, &npu_ids).await;
    let (npu_text, npu_color) = npu_catalog_row(&registry.npu);
    table.add_row(vec![
        Cell::new("NPU catalog").fg(Color::White),
        Cell::new(&npu_text).fg(npu_color),
    ]);
    drop(spin);
    {
        let mut out = stdout().lock();
        let _ = writeln!(out, "{table}");
    }
    ok("The registry cache is fresh.");
    hint("Next: apply what is new — `xenon upgrade`, or a scope — `xenon upgrade --engine --yes`");
    Ok(())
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
            Some("changed") => (
                "installed, changed upstream — run `xenon upgrade --models`".to_string(),
                Color::Yellow
            ),
            Some("current") => ("installed, up to date".to_string(), Color::Green),
            _ => ("installed".to_string(), Color::Green)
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
