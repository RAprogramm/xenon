// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The NPU rows of the update table: the disk check of the models the
//! configuration names, and the catalog row the table closes with.

use comfy_table::{Cell, Color, Table};

use crate::{
    cli::{output::warn, spinner::Spinner},
    config::Config,
    knowledge::upstream::note,
    npu::{checked_in_parallel, load_manifest},
    registry::{npu::npu_dir, upstream::UpstreamNpu}
};

/// Add one row per NPU model the configuration names, with its disk state.
///
/// The manifest of the configured Halogen Flash decides what a complete
/// model is; a name the manifest does not carry is reported as such instead
/// of disappearing from the report. A manifest that cannot be read is named
/// in a warning, and the table carries the rest. Every model is checked at
/// once on its own thread, and the bar steps forward as each check lands.
///
/// # Arguments
///
/// * `config` — the configuration the named models come from.
/// * `table` — the table the rows land in.
/// * `spin` — the guard the check names its stage on and steps forward.
/// * `ids` — the model ids the configuration names.
pub(super) async fn npu_model_rows(
    config: &Config,
    table: &mut Table,
    spin: &Spinner,
    ids: &[String]
) {
    if ids.is_empty() {
        return;
    }
    spin.stage("Reading the NPU manifest...");
    let manifest = match load_manifest(config).await {
        Ok(manifest) => manifest,
        Err(error) => {
            warn(&format!(
                "xenon could not read the NPU manifest: {error} — the NPU models are not listed"
            ));
            return;
        }
    };
    spin.stage("Checking the files on disk...");
    let results = checked_in_parallel(manifest, ids, npu_dir(), spin).await;
    for (id, result) in ids.iter().zip(results) {
        let (state, color) = match result {
            Some(result) if result.missing == 0 && result.wrong == 0 => {
                ("installed".to_string(), Color::Green)
            }
            Some(result) => (
                format!("{} — run `xenon upgrade --npu` to fetch", result.state),
                Color::Yellow
            ),
            None => (
                "not in the Halogen Flash manifest".to_string(),
                Color::DarkGrey
            )
        };
        table.add_row(vec![
            Cell::new(id.clone()).fg(Color::White),
            Cell::new(state).fg(color),
        ]);
    }
}

/// The NPU catalog row: what the live read found beside the static list.
///
/// A model the static catalog does not know carries the note the learn
/// research wrote, so the table says what the model is for, not only that
/// it appeared.
pub(super) fn npu_catalog_row(entries: &[UpstreamNpu]) -> (String, Color) {
    if entries.is_empty() {
        return (
            "the catalog was not read — the static list answers".to_string(),
            Color::DarkGrey
        );
    }
    let unknown: Vec<&UpstreamNpu> = entries.iter().filter(|entry| !entry.known).collect();
    if unknown.is_empty() {
        (
            format!(
                "{} models, all known — `xenon model npu list` shows them",
                entries.len()
            ),
            Color::Green
        )
    } else {
        let named: Vec<String> = unknown.iter().map(|entry| entry.name.clone()).collect();
        let notes: Vec<String> = unknown
            .iter()
            .filter_map(|entry| {
                note(&entry.name).map(|note| format!("{} ({})", entry.name, clipped(&note, 80)))
            })
            .collect();
        let mut row = format!(
            "{} models; new upstream: {}",
            entries.len(),
            named.join(", ")
        );
        if !notes.is_empty() {
            use std::fmt::Write as _;
            let _ = writeln!(row, "\nlearned notes: {}", notes.join("; "));
        }
        (row, Color::Yellow)
    }
}

/// The note trimmed to the width the table cell takes.
fn clipped(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let cut: String = text.chars().take(width).collect();
    format!("{cut}…")
}
