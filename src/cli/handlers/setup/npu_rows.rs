// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The NPU rows of the update table: the disk check of the models the
//! configuration names, and the catalog row the table closes with.

use comfy_table::Color;

use crate::{
    cli::{
        output::{UpdateRow, warn},
        spinner::Spinner
    },
    config::Config,
    npu::{checked_in_parallel, load_manifest},
    registry::{npu::npu_dir, upstream::UpstreamNpu}
};

/// The row of an NPU model the configuration names, with its disk state.
///
/// The manifest of the configured Halogen Flash decides what a complete
/// model is; a name the manifest does not carry is reported as such instead
/// of disappearing from the report. The version columns stay a dash — an NPU
/// model carries no version of its own — and the status is the short verdict.
/// A model whose files are incomplete gets the `partial` verdict, and the
/// fetch command travels as a warning line under the table, not inside the
/// verdict cell. A manifest that cannot be read is named in a warning, and
/// the rows carry the rest. Every model is checked at once on its own
/// thread, and the bar steps forward as each check lands.
///
/// # Arguments
///
/// * `config` — the configuration the named models come from.
/// * `spin` — the guard the check names its stage on and steps forward.
/// * `ids` — the model ids the configuration names.
/// * `action_hints` — collects the fetch command of every incomplete model.
pub(super) async fn npu_model_rows(
    config: &Config,
    spin: &Spinner,
    ids: &[String],
    action_hints: &mut Vec<String>
) -> Vec<(UpdateRow, Color)> {
    if ids.is_empty() {
        return Vec::new();
    }
    spin.stage("Reading the NPU manifest...");
    let manifest = match load_manifest(config).await {
        Ok(manifest) => manifest,
        Err(error) => {
            warn(&format!(
                "Xenon could not read the NPU manifest: {error} — the NPU models are not listed"
            ));
            return Vec::new();
        }
    };
    spin.stage("Checking the files on disk...");
    let results = checked_in_parallel(manifest, ids, npu_dir(), spin).await;
    ids.iter()
        .zip(results)
        .map(|(id, result)| {
            let (status, color, up_to_date) = match result {
                Some(result) if result.missing == 0 && result.wrong == 0 => {
                    ("up to date".to_string(), Color::Green, true)
                }
                Some(_) => {
                    action_hints.push(format!(
                        "`{id}` is partial — run `xenon upgrade --npu` to fetch"
                    ));
                    ("partial".to_string(), Color::Yellow, false)
                }
                None => (
                    "not in the Halogen Flash manifest".to_string(),
                    Color::DarkGrey,
                    true
                )
            };
            (
                UpdateRow {
                    component: id.clone(),
                    current: String::from("—"),
                    latest: String::from("—"),
                    status,
                    up_to_date
                },
                color
            )
        })
        .collect()
}

/// How many new model names the catalog row lists before it truncates.
const NAMED_NEW: usize = 5;

/// The NPU catalog row: how many models the live read found, how many of
/// them the static catalog does not know, and the names of those.
///
/// The row carries the count, the number of new models, and their names, so
/// the table stays one line wide. The research notes stay in the knowledge
/// base, where `xenon learn` and the `docs` tool read them.
pub(super) fn npu_catalog_row(entries: &[UpstreamNpu]) -> (String, String, String, Color) {
    if entries.is_empty() {
        return (
            "—".to_string(),
            "—".to_string(),
            "the catalog was not read — the static list answers".to_string(),
            Color::DarkGrey
        );
    }
    let total = format!("{} models", entries.len());
    let unknown: Vec<&UpstreamNpu> = entries.iter().filter(|entry| !entry.known).collect();
    if unknown.is_empty() {
        return (
            total,
            "all known".to_string(),
            "up to date".to_string(),
            Color::Green
        );
    }
    let mut named: Vec<String> = unknown
        .iter()
        .take(NAMED_NEW)
        .map(|entry| entry.name.clone())
        .collect();
    if unknown.len() > NAMED_NEW {
        named.push("…".to_string());
    }
    (
        total,
        format!("{} new", unknown.len()),
        named.join(", "),
        Color::Yellow
    )
}
