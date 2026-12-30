// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The NPU rows of the update table: the disk check of the NPU models the
//! configuration names.

use comfy_table::Color;

use crate::{
    cli::{
        output::{UpdateRow, warn},
        spinner::Spinner
    },
    config::Config,
    npu::{checked_in_parallel, load_manifest},
    registry::npu::npu_dir
};

/// The row of an NPU model the configuration names, with its disk state.
///
/// The manifest of the configured Halogen Flash decides what a complete
/// model is; a name the manifest does not carry is reported as such instead
/// of disappearing from the report. The LATEST column stays a dash — an
/// NPU model carries no upstream date of its own — and the status is the
/// short verdict. A model whose files are incomplete gets the `partial`
/// verdict, and the fetch command travels as a warning line under the
/// table, not inside the verdict cell. A manifest that cannot be read is
/// named in a warning, and the rows carry the rest. Every model is checked
/// at once on its own thread, and the line names the check while it runs.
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
                "Xenon could not read the NPU manifest: {error}. The NPU models are not listed."
            ));
            return Vec::new();
        }
    };
    spin.stage("Checking the NPU models on disk...");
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
                        "`{id}` is partial. Run `xenon upgrade --npu` to fetch."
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
                    current: String::from("installed"),
                    latest: String::from("—"),
                    status,
                    up_to_date
                },
                color
            )
        })
        .collect()
}
