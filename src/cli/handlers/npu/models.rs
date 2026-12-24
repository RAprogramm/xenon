// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The NPU models: what the server can serve, what is on disk, and the fetch
//! of the files that are missing.

use std::io::{BufWriter, Write, stdout};

use crate::{
    cli::{
        output::{ColorScheme, field, scheme, warn},
        spinner::Spinner
    },
    config::Config,
    error::{AppError, AppResult},
    npu::{
        check_npu_models, checked_on_disk, configured_npu_ids, fetch_npu_models, load_manifest
    },
    registry::npu::{ModelCheckResult, NpuDevice},
    server::{resident_sidecars, server_answers}
};

/// Print one line per checked model: its state, its files, its size.
///
/// # Arguments
///
/// * `results` — the check results, in the order they were asked for.
/// * `colors` — the palette the state is colored with.
/// * `indent` — the spaces before the model name.
pub fn print_model_check_results(
    results: &[ModelCheckResult],
    colors: &ColorScheme,
    indent: usize
) {
    let mut out = BufWriter::new(stdout().lock());
    for result in results {
        let state = if result.missing == 0 && result.wrong == 0 {
            colors.colorize("green", &result.state)
        } else {
            colors.colorize("yellow", &result.state)
        };
        let _ = writeln!(
            out,
            "{pad:<width$}  {id:<26}  {state}  {good}/{total} files · {gib:.1} GiB",
            pad = "",
            id = result.id,
            good = result.good,
            total = result.total,
            gib = result.size_gib,
            width = indent
        );
    }
    let _ = out.flush();
}

/// Show NPU status.
pub async fn npu_status(config: &Config) -> AppResult<()> {
    let colors = scheme();
    let model_ids = configured_npu_ids(config);
    let device = NpuDevice::resolve();
    {
        let mut out = stdout().lock();
        let _ = out.write_all("NPU — the models that run on the accelerator\n\n".as_bytes());
        field(
            "Device",
            &match (&device, model_ids.is_empty()) {
                (Some(found), _) => colors.colorize("green", &found.path.to_string_lossy()),
                (None, true) => colors.colorize(
                    "dim",
                    "none on the machine, and HALOGEN_NPU_MODELS names none"
                ),
                (None, false) => colors.colorize(
                    "yellow",
                    "none found — `xenon model npu host-check` shows the gates that block it"
                )
            }
        );
        field(
            "Named",
            &if model_ids.is_empty() {
                colors.colorize("yellow", "HALOGEN_NPU_MODELS names none")
            } else {
                model_ids.join(", ")
            }
        );
        if !model_ids.is_empty() {
            let _ = out.write_all(b"\n  On disk\n");
        }
    }
    if !model_ids.is_empty() {
        let results = checked_on_disk(config, &model_ids).await?;
        print_model_check_results(&results, colors, 2);
    }
    let serving = {
        let _spin = Spinner::start("Reading the resident models...");
        npu_serving(config, model_ids.is_empty()).await?
    };
    {
        let mut out = stdout().lock();
        let _ = out.write_all(b"\n");
        field("Resident now", &serving);
        let _ = out.write_all(b"\n");
        let _ = out.write_all(
            "Run `xenon model npu host-check` for the gates, `xenon model npu probe` for live timings.\n"
                .as_bytes()
        );
    }
    Ok(())
}

/// Report which NPU models the running server holds.
///
/// # Arguments
///
/// * `config` — the loaded configuration the port and the key come from.
/// * `none_named` — whether `HALOGEN_NPU_MODELS` names no model.
///
/// # Errors
///
/// Returns an error when the server probe fails.
async fn npu_serving(config: &Config, none_named: bool) -> AppResult<String> {
    let colors = scheme();
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    if server_answers(port, &api_key).await? {
        match resident_sidecars(config).await? {
            loaded if loaded.is_empty() && none_named => {
                Ok(colors.colorize("yellow", "the server answers with no NPU model"))
            }
            loaded if loaded.is_empty() => {
                Ok(colors.colorize("yellow", "none resident yet — they load on first use"))
            }
            loaded => Ok(loaded.join(", "))
        }
    } else {
        Ok(colors.colorize("yellow", "the server is not running"))
    }
}

/// List all NPU models from manifest.
pub async fn list_npu_models(config: &Config) -> AppResult<()> {
    let manifest = load_manifest(config).await?;
    let rows = manifest.list();
    let name_width = rows
        .iter()
        .map(|(id, _, _, _)| id.len())
        .max()
        .unwrap_or(0)
        .max(4);
    let mut out = BufWriter::new(stdout().lock());
    let _ = out.write_all("NPU models — what the server can serve\n\n".as_bytes());
    let _ = writeln!(
        out,
        "  {model:<name_width$}  {task:<12}{size:>9}",
        model = "MODEL",
        task = "TASK",
        size = "SIZE"
    );
    for (id, task, size_gib, devices) in &rows {
        let _ = writeln!(
            out,
            "  {id:<name_width$}  {task:<12}{size_gib:>7.1} GiB{devices}"
        );
    }
    let _ = out.flush();
    Ok(())
}

/// Check NPU models against the manifest and print the result.
pub async fn check_cmd(config: &Config, ids: &[String]) -> AppResult<()> {
    let report = check_npu_models(config, ids).await?;
    let mut out = stdout().lock();
    let _ = writeln!(out, "Files under {}", report.dir.display());
    print_model_check_results(&report.results, scheme(), 0);
    if !report.incomplete.is_empty() {
        let _ = out.write_all(b"\n");
        let _ = writeln!(
            out,
            "Not on disk for this Halogen Flash version: {}. Run: `xenon model npu fetch`",
            report.incomplete.join(", ")
        );
        return Err(AppError::Generic {
            message: "NPU models incomplete".to_string()
        });
    }
    let _ = out.write_all(b"\n");
    let _ = out.write_all(
        "Every named model is here at the size and checksum this Halogen Flash version expects.\n"
            .as_bytes()
    );
    Ok(())
}

/// Fetch the missing NPU model files and print the result.
pub async fn fetch_cmd(config: &Config, ids: &[String]) -> AppResult<()> {
    let report = fetch_npu_models(config, ids).await?;
    {
        let mut out = BufWriter::new(stdout().lock());
        if report.total > 0 {
            let _ = writeln!(
                out,
                "\nFetching {} file(s) into {} ...",
                report.total,
                report.dir.display()
            );
        }
        for (index, (model, path)) in report.downloaded.iter().enumerate() {
            let _ = writeln!(out, "  {}/{} {model}/{path}", index + 1, report.total);
            let _ = writeln!(out, "  downloaded and checked: {model}/{path}");
        }
        if !report.failed_first.is_empty() {
            let _ = out.write_all(b"\n");
            let _ = out.flush();
            warn(&format!(
                "{} of {} files came back wrong — trying again",
                report.failed_first.len(),
                report.total
            ));
            for line in &report.failed_first {
                let _ = writeln!(out, "{line}");
            }
        }
        if report.total > 0 {
            let _ = out.write_all(b"\n");
        }
        let _ = out.flush();
    }
    check_cmd(config, ids).await
}
