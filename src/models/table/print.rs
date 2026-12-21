// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT
//! The tables the models command prints.

use std::collections::HashMap;

use comfy_table::{Attribute, Cell, Color, ContentArrangement, Table, presets};

use super::{
    cells::{format_details_cell, format_location_cell, format_size_cell, format_status_cell},
    display::{ModelDisplay, ModelGroup, collect_model_displays, matches_filter, sort_models}
};
use crate::{
    cli::output::{ColorScheme, hint, warn},
    config::Config,
    error::{AppError, AppResult},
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
    if !names_only {
        let _spin = crate::cli::spinner::Spinner::start("Collecting the model facts...");
        refresh_registry().await;
    }
    let displays = collect_model_displays(config)?;
    let filtered: Vec<_> = displays
        .into_iter()
        .filter(|m| matches_filter(m, &filter))
        .collect();
    if filtered.is_empty() {
        eprintln!("No model matches the filter.");
        return Ok(());
    }
    let mut sorted = filtered;
    sort_models(&mut sorted, sort_by, reverse);
    if names_only {
        for m in sorted {
            println!("{}", m.name);
        }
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
    println!("Models — the catalog of peonist-ai on Hugging Face");
    println!();
    for model in catalog {
        println!("  {model}");
    }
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
        (ModelGroup::NpuSidecar, "Models on the accelerator")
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
    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![
            Cell::new("MODEL")
                .fg(Color::Cyan)
                .add_attribute(Attribute::Bold),
            Cell::new("STATUS")
                .fg(Color::Cyan)
                .add_attribute(Attribute::Bold),
            Cell::new("SIZE")
                .fg(Color::Cyan)
                .add_attribute(Attribute::Bold),
            Cell::new("LOCATION")
                .fg(Color::Cyan)
                .add_attribute(Attribute::Bold),
            Cell::new("DETAILS")
                .fg(Color::Cyan)
                .add_attribute(Attribute::Bold),
        ]);
    for m in models {
        let status = format_status_cell(m);
        let size = format_size_cell(m);
        let location = format_location_cell(m);
        let details = format_details_cell(m);
        table.add_row(vec![
            Cell::new(m.name.clone()).fg(Color::White),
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
