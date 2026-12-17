// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT
//! The tables the models command prints.

use std::collections::HashMap;

use comfy_table::{Attribute, Cell, ContentArrangement, Table, presets};

use super::{
    cells::{format_details_cell, format_location_cell, format_size_cell, format_status_cell},
    display::{ModelDisplay, ModelGroup, collect_model_displays, matches_filter, sort_models}
};
use crate::{
    cli::output::{ColorScheme, scheme},
    config::Config,
    error::{AppError, AppResult}
};

/// Print professional models table.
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
    _colors: &ColorScheme
) -> AppResult<()> {
    if filter == crate::cli::args::ModelFilter::Remote {
        return print_remote_catalog().await;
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
        crate::cli::args::GroupBy::Type => print_grouped_by_type(&sorted),
        crate::cli::args::GroupBy::Size => {
            print_single_table(&sorted_refs, "All Models (by Size)");
        }
        crate::cli::args::GroupBy::Name => {
            print_single_table(&sorted_refs, "All Models (by Name)");
        }
        crate::cli::args::GroupBy::Status => print_grouped_by_status(&sorted)
    }

    crate::cli::output::hint(
        "Next: install a model — `xenon model install <model>`, the report — `xenon model status`"
    );

    Ok(())
}

/// Print the model catalog the upstream account publishes on Hugging Face.
async fn print_remote_catalog() -> AppResult<()> {
    let catalog = crate::registry::upstream::fetch_catalog()
        .await
        .map_err(|error| AppError::Generic {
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

fn print_grouped_by_type(models: &[ModelDisplay]) {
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
            print_single_table(list, title);
        }
    }
}

fn print_grouped_by_status(models: &[ModelDisplay]) {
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
        print_single_table(&running, "Running");
    }
    if !installed.is_empty() {
        print_single_table(&installed, "Installed");
    }
    if !available.is_empty() {
        print_single_table(&available, "Available");
    }
}

fn print_single_table(models: &[&ModelDisplay], title: &str) {
    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![
            Cell::new("MODEL").add_attribute(Attribute::Bold),
            Cell::new("STATUS").add_attribute(Attribute::Bold),
            Cell::new("SIZE").add_attribute(Attribute::Bold),
            Cell::new("LOCATION").add_attribute(Attribute::Bold),
            Cell::new("DETAILS").add_attribute(Attribute::Bold),
        ]);

    for m in models {
        let status = format_status_cell(m);
        let size = format_size_cell(m);
        let location = format_location_cell(m);
        let details = format_details_cell(m);

        table.add_row(vec![
            Cell::new(m.name.clone()),
            status,
            size,
            location,
            details,
        ]);
    }

    if !title.is_empty() && title != "All Models (by Size)" && title != "All Models (by Name)" {
        let colors = scheme();
        println!();
        println!("{}", colors.colorize("bold", title));
    }
    println!("{table}");
}
