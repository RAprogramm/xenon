// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

use std::{
    collections::HashMap,
    io::{BufWriter, Write, stderr, stdout}
};

use comfy_table::{Cell, Color};

use crate::{
    cli::{
        output::{
            ColorScheme, MODEL_LIST_FIELDS, header_cells, hint, hint_stderr, model_list_document,
            name_list_document, print_json_result, select_fields, styled_table, warn
        },
        spinner::Spinner
    },
    config::Config,
    error::{AppError, AppResult},
    models::table::{
        cells::{format_details_cell, format_location_cell, format_size_cell, format_status_cell},
        display::{ModelDisplay, ModelGroup, collect_model_displays, matches_filter, sort_models}
    },
    registry::upstream::{fetch_catalog, refresh}
};

/// Print professional models table.
///
/// The upstream facts come first: the table reads the registry, so the
/// registry is refreshed before one row is built. A fresh cache answers at
/// once, a stale one is fetched, and an offline machine keeps the last
/// answer and is told about it. `--names-only` skips the refresh: the names
/// do not depend on the registry, and the completion paths expect no wait.
///
/// # Errors
///
/// Returns an error when the running model cannot be determined, the NPU
/// manifest cannot be read, or the remote catalog cannot be fetched.
pub async fn print_models_table(
    config: &Config,
    filter: crate::cli::args::ModelFilter,
    group_by: crate::cli::args::GroupBy,
    sort_by: crate::cli::args::SortBy,
    reverse: bool,
    names_only: bool,
    colors: &ColorScheme
) -> AppResult<()> {
    if filter == crate::cli::args::ModelFilter::Remote {
        return print_remote_catalog().await;
    }
    let displays = gathered_rows(config, filter, names_only).await?;
    if displays.is_empty() {
        let _ = stderr().lock().write_all(b"No model matches the filter.\n");
        return Ok(());
    }
    let mut sorted = displays;
    sort_models(&mut sorted, sort_by, reverse);
    if names_only {
        let mut out = BufWriter::new(stdout().lock());
        for m in sorted {
            let _ = writeln!(out, "{}", m.name);
        }
        let _ = out.flush();
        return Ok(());
    }
    let sorted_refs: Vec<&ModelDisplay> = sorted.iter().collect();
    match group_by {
        crate::cli::args::GroupBy::Type => print_grouped_by_type(&sorted, colors),
        crate::cli::args::GroupBy::Size | crate::cli::args::GroupBy::Name => {
            print_single_table(&sorted_refs, None, colors);
        }
        crate::cli::args::GroupBy::Status => print_grouped_by_status(&sorted, colors)
    }
    hint(
        "Next: install a model — `xenon model install <model>`, the report — `xenon model status`"
    );
    Ok(())
}

/// Print the model list as one JSON document.
///
/// The fields are checked before the rows are gathered: a bad `--fields`
/// fails at once, without the wait for the registry and the disk. The
/// remote filter lists the catalog names, one item per name.
///
/// # Errors
///
/// Returns an error when a requested field is unknown, the running model
/// cannot be determined, or the remote catalog cannot be fetched.
pub(crate) async fn print_models_list_json(
    config: &Config,
    filter: crate::cli::args::ModelFilter,
    sort_by: crate::cli::args::SortBy,
    reverse: bool,
    limit: Option<usize>,
    fields: &[String]
) -> AppResult<()> {
    let selected = select_fields(MODEL_LIST_FIELDS, fields)?;
    if filter == crate::cli::args::ModelFilter::Remote {
        let catalog = fetch_catalog().await.map_err(|error| AppError::Generic {
            message: format!(
                "Couldn't reach Hugging Face. Check your internet connection and run `xenon model \
                     list remote` again: {error}"
            )
        })?;
        return print_json_result(Ok(name_list_document(&catalog, limit)));
    }
    let spinner = Spinner::start("Reading the upstream catalog...");
    refresh_registry().await;
    spinner.stage("Measuring the model folders...");
    let mut models = collect_model_displays(config)?
        .into_iter()
        .filter(|m| matches_filter(m, &filter))
        .collect::<Vec<_>>();
    drop(spinner);
    sort_models(&mut models, sort_by, reverse);
    print_json_result(Ok(model_list_document(&models, limit, &selected)))?;
    hint_stderr(
        "Next: install a model — `xenon model install <model>`, the report — `xenon model status`"
    );
    Ok(())
}

/// Read the rows the table prints, naming the work as it moves.
///
/// The registry is read first and the folders on the disk are measured next.
/// The line turns from one to the other, so a machine that is busy says what
/// it is doing instead of going quiet until the table is whole. `--names-only`
/// skips the registry: the names carry no fact the registry answers.
///
/// # Errors
///
/// Returns an error when the running model cannot be determined or the NPU
/// manifest cannot be read.
async fn gathered_rows(
    config: &Config,
    filter: crate::cli::args::ModelFilter,
    names_only: bool
) -> AppResult<Vec<ModelDisplay>> {
    if names_only {
        return collect_model_displays(config);
    }
    let spinner = Spinner::start("Reading the upstream catalog...");
    refresh_registry().await;
    spinner.stage("Measuring the model folders...");
    let displays = collect_model_displays(config)?
        .into_iter()
        .filter(|m| matches_filter(m, &filter))
        .collect();
    drop(spinner);
    Ok(displays)
}

/// Refresh the upstream registry the table reads.
///
/// A failure keeps the answer the machine already holds: an offline machine
/// still gets its table, and the warning names the reason.
async fn refresh_registry() {
    if let Err(error) = refresh().await {
        warn(&format!(
            "xenon could not reach the upstream catalog: {error} — the table shows the last known facts"
        ));
    }
}

/// Print the model catalog the upstream account publishes on Hugging Face.
async fn print_remote_catalog() -> AppResult<()> {
    let catalog = fetch_catalog().await.map_err(|error| AppError::Generic {
        message: format!(
            "Couldn't reach Hugging Face. Check your internet connection and run `xenon model \
                 list remote` again: {error}"
        )
    })?;
    let mut out = BufWriter::new(stdout().lock());
    let _ = out.write_all("Models — the catalog of peonist-ai on Hugging Face\n\n".as_bytes());
    for model in catalog {
        let _ = writeln!(out, "  {model}");
    }
    let _ = out.flush();
    Ok(())
}

fn print_grouped_by_type(models: &[ModelDisplay], colors: &ColorScheme) {
    let mut groups: HashMap<ModelGroup, Vec<&ModelDisplay>> = HashMap::new();
    for m in models {
        groups.entry(m.group).or_default().push(m);
    }
    let group_order = [
        (ModelGroup::GpuMain, "Models on the graphics processor"),
        (ModelGroup::GpuPreview, "Preview models"),
        (ModelGroup::NpuSidecar, "Models on the accelerator"),
        (ModelGroup::Local, "Added models")
    ];
    for (group, title) in group_order {
        if let Some(list) = groups.get(&group)
            && !list.is_empty()
        {
            print_single_table(list, Some(title), colors);
        }
    }
}

fn print_grouped_by_status(models: &[ModelDisplay], colors: &ColorScheme) {
    let mut running = Vec::new();
    let mut installed = Vec::new();
    let mut available = Vec::new();
    for m in models {
        if m.running {
            running.push(m);
        } else if m.state.on_disk() {
            installed.push(m);
        } else {
            available.push(m);
        }
    }
    if !running.is_empty() {
        print_single_table(&running, Some("Running"), colors);
    }
    if !installed.is_empty() {
        print_single_table(&installed, Some("Installed"), colors);
    }
    if !available.is_empty() {
        print_single_table(&available, Some("Available"), colors);
    }
}

fn print_single_table(models: &[&ModelDisplay], title: Option<&str>, colors: &ColorScheme) {
    let mut table = styled_table();
    table.set_header(header_cells(&[
        "MODEL", "STATUS", "SIZE", "LOCATION", "DETAILS"
    ]));
    for m in models {
        let status = format_status_cell(m);
        let size = format_size_cell(m);
        let location = format_location_cell(m);
        let details = format_details_cell(m);
        table.add_row(vec![
            Cell::new(m.label.clone()).fg(Color::White),
            status,
            size,
            location,
            details,
        ]);
    }
    if let Some(title) = title {
        println!();
        println!("{}", colors.colorize("light_blue", title));
    }
    println!("{table}");
}
