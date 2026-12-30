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

/// The answer of a model the files on disk are not complete.
const PARTIAL: &str = "partial";
/// The answer of a model whose files match the revision the manifest states.
const UP_TO_DATE: &str = "up to date";
/// The answer of a name the manifest of the configured image holds no entry
/// for.
const ABSENT: &str = "not in the manifest";
/// The length of the revision prefix the report shows: long enough to
/// identify the revision the way git abbreviates it, short enough for the
/// whole table to hold the width of a standard 80-column terminal.
const REVISION_PREFIX: usize = 8;

/// The revision as the report shows it: the prefix of the revision the
/// manifest states, the whole revision when it is shorter.
fn short_revision(revision: &str) -> &str {
    revision.get(..REVISION_PREFIX).unwrap_or(revision)
}

/// The row of an NPU model the configuration names, with its disk state.
///
/// The manifest of the configured Halogen Flash states the revision every
/// model is pinned to, and both value columns carry a short prefix of it,
/// so the table holds the width of a standard terminal: LATEST the
/// revision the manifest states, CURRENT the revision the files on disk
/// carry. The two read the same revision while every file the manifest
/// lists is whole, and CURRENT reads `partial` while the fetch of the rest
/// is outstanding; STATUS reads the comparison of the two. A name the
/// manifest does not carry keeps the row and states `not in the manifest`
/// in every cell instead of disappearing from the report. A manifest that
/// cannot be read is named in a
/// warning, and the rows carry the rest. Every model is checked at once on its
/// own thread, and the line names the model whose check runs.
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
    let results = checked_in_parallel(manifest.clone(), ids, npu_dir(), spin).await;
    ids.iter()
        .zip(results)
        .map(|(id, result)| {
            let revision = manifest.models.get(id).map_or(ABSENT, |model| {
                if model.revision.is_empty() {
                    ABSENT
                } else {
                    short_revision(&model.revision)
                }
            });
            let (current, status, color, up_to_date) = match result {
                Some(result) if result.missing == 0 && result.wrong == 0 => {
                    (revision, UP_TO_DATE, Color::Green, true)
                }
                Some(_) => {
                    action_hints.push(format!(
                        "`{id}` is partial. Run `xenon upgrade --npu` to fetch."
                    ));
                    (PARTIAL, PARTIAL, Color::Yellow, false)
                }
                None => (ABSENT, ABSENT, Color::DarkGrey, true)
            };
            (
                UpdateRow {
                    component: id.clone(),
                    current: String::from(current),
                    latest: String::from(revision),
                    status: String::from(status),
                    up_to_date
                },
                color
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_revision_shows_its_prefix() {
        assert_eq!(
            short_revision("0123456789abcdef0123456789abcdef01234567"),
            "01234567"
        );
    }

    #[test]
    fn a_shorter_revision_shows_the_whole_of_it() {
        assert_eq!(short_revision("abc123"), "abc123");
    }
}
