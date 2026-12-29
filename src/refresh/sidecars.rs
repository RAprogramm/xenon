// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The NPU scope of an upgrade: fetch the missing sidecar models.

use crate::{
    cli::output::{info, ok, warn},
    config::Config,
    error::AppResult,
    npu::{check_fetch::FetchReport, fetch_npu_models},
    registry::npu::npu_models
};

/// Fetch the NPU models the configuration names and the disk misses.
///
/// The fetch report decides the closing line: when every named model is in
/// place the scope confirms it, and a model the fetch left incomplete names
/// itself — its files missing or wrong, its size — with the command that
/// downloads what is missing. A file that fails stays a warning and the run
/// goes on, the way the models scope treats a partial outcome; a download
/// that fails outright ends the run with an error.
///
/// # Arguments
///
/// * `config` — the loaded configuration; `HALOGEN_NPU_MODELS` names them.
///
/// # Errors
///
/// Returns an error when the fetch fails.
pub async fn upgrade_npu(config: &Config) -> AppResult<()> {
    let Some(ids) = npu_models(config) else {
        warn("The configuration names no NPU models. Name them in HALOGEN_NPU_MODELS first.");
        return Ok(());
    };
    info(&format!("Fetching the NPU models: {ids}"));
    let id_list: Vec<String> = ids.split(',').map(str::trim).map(String::from).collect();
    let report = fetch_npu_models(config, &id_list).await?;
    match fetch_outcome(&report) {
        None => ok("The NPU models are in place."),
        Some(line) => warn(&line)
    }
    Ok(())
}

/// The line the scope ends the fetch on: `None` when every named model is in
/// place, and otherwise the warning that names each incomplete model — the
/// files missing or wrong of its total, its size — with the command that
/// downloads what is missing.
#[must_use]
fn fetch_outcome(report: &FetchReport) -> Option<String> {
    let incomplete: Vec<String> = report
        .check
        .results
        .iter()
        .filter(|result| result.missing > 0 || result.wrong > 0)
        .map(|result| {
            format!(
                "{id} — {wrong} of {total} files missing or wrong ({gib:.1} GiB)",
                id = result.id,
                wrong = result.missing + result.wrong,
                total = result.total,
                gib = result.size_gib
            )
        })
        .collect();
    if incomplete.is_empty() {
        return None;
    }
    Some(format!(
        "Not in place for this Halogen Flash version: {}. Run `xenon model npu fetch` to download what is missing.",
        incomplete.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::{npu::check_fetch::CheckReport, registry::npu::ModelCheckResult};

    fn result(
        id: &str,
        good: usize,
        total: usize,
        missing: usize,
        wrong: usize
    ) -> ModelCheckResult {
        let state = if missing == 0 && wrong == 0 {
            "complete".to_string()
        } else {
            format!("{missing} missing, {wrong} wrong")
        };
        ModelCheckResult {
            id: id.to_string(),
            state,
            good,
            total,
            size_gib: 2.5,
            missing,
            wrong
        }
    }

    fn report(results: Vec<ModelCheckResult>) -> FetchReport {
        let incomplete: Vec<String> = results
            .iter()
            .filter(|result| result.missing > 0 || result.wrong > 0)
            .map(|result| result.id.clone())
            .collect();
        let dir = PathBuf::from("/models/halogen/npu");
        FetchReport {
            check: CheckReport {
                dir: dir.clone(),
                results,
                incomplete
            },
            dir,
            total: 0,
            downloaded: Vec::new(),
            failed_first: Vec::new(),
            retried: 0
        }
    }

    #[test]
    fn a_fetch_that_lands_every_file_ends_on_no_warning() {
        let report = report(vec![result("whisper", 3, 3, 0, 0)]);
        assert!(fetch_outcome(&report).is_none());
    }

    #[test]
    fn a_fetch_that_leaves_files_behind_names_them_and_the_retry() {
        let report = report(vec![
            result("whisper", 3, 3, 0, 0),
            result("klein", 1, 4, 2, 1),
        ]);
        let line = fetch_outcome(&report).expect("the incomplete fetch warns");
        assert!(line.contains("klein"), "{line}");
        assert!(line.contains("3 of 4 files missing or wrong"), "{line}");
        assert!(line.contains("2.5 GiB"), "{line}");
        assert!(line.contains("xenon model npu fetch"), "{line}");
        assert!(
            !line.contains("The NPU models are in place"),
            "the warning never claims the models are in place: {line}"
        );
    }
}
