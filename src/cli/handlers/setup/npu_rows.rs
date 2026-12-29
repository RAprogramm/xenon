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
/// thread, and the line names the check while it runs.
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
                    current: String::from("—"),
                    latest: String::from("—"),
                    status,
                    up_to_date,
                    new_models: Vec::new()
                },
                color
            )
        })
        .collect()
}

/// How many new model names the line under the table lists before it
/// truncates.
const NAMED_NEW: usize = 5;

/// The NPU catalog row: what the live read of the catalog found, and the
/// verdict the table closes with.
///
/// The verdict cell stays short: the count of the models the static catalog
/// does not know, `up to date` when it knows them all, and `not read` when
/// the read answered nothing. The names travel as their own list on the row:
/// the text report prints them as one line under the table, and the JSON
/// document carries every one of them as `new_models`. The research notes
/// stay in the knowledge base, where `xenon learn` and the `docs` tool read
/// them.
///
/// # Arguments
///
/// * `entries` — the NPU catalog the upstream read answered.
/// * `action_hints` — collects the line that names the new models.
pub(super) fn npu_catalog_row(
    entries: &[UpstreamNpu],
    action_hints: &mut Vec<String>
) -> (UpdateRow, Color) {
    if entries.is_empty() {
        return (
            UpdateRow {
                component:  String::from("NPU catalog"),
                current:    String::from("—"),
                latest:     String::from("—"),
                status:     String::from("not read"),
                up_to_date: true,
                new_models: Vec::new()
            },
            Color::DarkGrey
        );
    }
    let names: Vec<String> = entries
        .iter()
        .filter(|entry| !entry.known)
        .map(|entry| entry.name.clone())
        .collect();
    let (status, color, up_to_date) = if names.is_empty() {
        (String::from("up to date"), Color::Green, true)
    } else {
        action_hints.push(new_model_line(&names));
        (format!("{} new", names.len()), Color::Yellow, false)
    };
    (
        UpdateRow {
            component: String::from("NPU catalog"),
            current: format!("{} models", entries.len()),
            latest: String::from("—"),
            status,
            up_to_date,
            new_models: names
        },
        color
    )
}

/// The line under the table that names the new models: how many there are,
/// the first [`NAMED_NEW`] of them, and the command that fetches one.
/// The sentence agrees with the count: singular for exactly one model.
fn new_model_line(names: &[String]) -> String {
    let listed = names
        .iter()
        .take(NAMED_NEW)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() == 1 {
        return format!(
            "1 new NPU model is available: {listed} The static catalog does not list it. Run `xenon upgrade --npu` to fetch the model `HALOGEN_NPU_MODELS` names."
        );
    }
    let more = if names.len() > NAMED_NEW { ", …" } else { "" };
    format!(
        "{} new NPU models are available: {listed}{more} The static catalog does not list them. Run `xenon upgrade --npu` to fetch the models `HALOGEN_NPU_MODELS` names.",
        names.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, known: bool) -> UpstreamNpu {
        UpstreamNpu {
            name: name.to_string(),
            repository: String::from("peonist-ai/halogen-npu-klein"),
            gib: 1.0,
            known
        }
    }

    #[test]
    fn the_verdict_stays_short_and_the_names_travel_on_the_row() {
        let mut hints = Vec::new();
        let entries = vec![
            entry("klein", true),
            entry("d1-2b", false),
            entry("lfm3-1.7b", false),
        ];
        let (row, color) = npu_catalog_row(&entries, &mut hints);
        assert_eq!(row.component, "NPU catalog");
        assert_eq!(row.current, "3 models");
        assert_eq!(row.status, "2 new");
        assert!(!row.up_to_date);
        assert_eq!(color, Color::Yellow);
        assert_eq!(
            row.new_models,
            vec![String::from("d1-2b"), String::from("lfm3-1.7b")]
        );
        assert_eq!(hints.len(), 1);
        assert!(
            hints[0].contains("2 new NPU models are available: d1-2b, lfm3-1.7b "),
            "{}",
            hints[0]
        );
    }

    #[test]
    fn the_line_names_five_models_and_closes_the_rest_with_an_ellipsis() {
        let names: Vec<String> = (0..7).map(|index| format!("model-{index}")).collect();
        let line = new_model_line(&names);
        assert!(
            line.starts_with("7 new NPU models are available: "),
            "{line}"
        );
        assert!(line.contains("model-4, … "), "{line}");
        assert!(!line.contains("model-5"), "{line}");
    }

    #[test]
    fn the_line_agrees_in_the_singular() {
        let line = new_model_line(&[String::from("d1-2b")]);
        assert_eq!(
            line,
            "1 new NPU model is available: d1-2b The static catalog does not list it. Run `xenon upgrade --npu` to fetch the model `HALOGEN_NPU_MODELS` names."
        );
    }

    #[test]
    fn a_catalog_the_static_knows_is_up_to_date() {
        let mut hints = Vec::new();
        let (row, color) = npu_catalog_row(&[entry("klein", true)], &mut hints);
        assert_eq!(row.status, "up to date");
        assert!(row.up_to_date);
        assert_eq!(
            row.new_models,
            Vec::<String>::new(),
            "no name travels: {:?}",
            row.new_models
        );
        assert_eq!(color, Color::Green);
        assert_eq!(hints, Vec::<String>::new(), "no line travels: {hints:?}");
    }

    #[test]
    fn a_catalog_that_answered_nothing_reads_as_not_read() {
        let mut hints = Vec::new();
        let (row, color) = npu_catalog_row(&[], &mut hints);
        assert_eq!(row.status, "not read");
        assert_eq!(row.current, "—");
        assert!(row.up_to_date);
        assert_eq!(color, Color::DarkGrey);
        assert_eq!(hints, Vec::<String>::new(), "no line travels: {hints:?}");
    }
}
