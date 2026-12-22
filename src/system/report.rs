// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The report of the machine, printed before anything else.
//!
//! The report has two parts: what the machine is made of, and whether it
//! meets what the engine needs. Both are read at the moment of the check, so
//! the numbers are the ones of the machine that runs the command.

use crate::{
    cli::output::{ColorScheme, heading},
    registry::gibibytes,
    system::{
        check::{MachineCheck, Requirement, State, check},
        machine::{MachineInfo, detect}
    }
};

/// The gibibytes of a number of bytes, for the user to read.
fn gibibytes_text(bytes: u64) -> String {
    format!("{} GiB", gibibytes(bytes))
}

/// The color the note of a missing row carries.
#[derive(Clone, Copy)]
enum MissingStyle {
    Dim,
    Yellow
}

impl MissingStyle {
    const fn color_name(self) -> &'static str {
        match self {
            Self::Dim => "dim",
            Self::Yellow => "yellow"
        }
    }
}

/// The content of one machine row: a value, or the note that replaces it when
/// the machine does not report it.
enum RowContent {
    Value(String),
    Missing(&'static str, MissingStyle)
}

/// One row of the machine report.
struct MachineRow {
    label:   &'static str,
    content: RowContent
}

/// The rows of the machine report, in the order they print.
fn machine_rows(info: &MachineInfo) -> Vec<MachineRow> {
    let graphics = info.gpu.as_ref().map_or_else(
        || MachineRow {
            label:   "Graphics",
            content: RowContent::Missing("no card found", MissingStyle::Dim)
        },
        |gpu| MachineRow {
            label:   "Graphics",
            content: RowContent::Value(format!(
                "{name} · {gtt} unified · {driver}",
                name = gpu.name,
                gtt = gibibytes_text(gpu.gtt_total),
                driver = gpu.driver
            ))
        }
    );
    let accelerator = info.npu.as_ref().map_or_else(
        || MachineRow {
            label:   "Accelerator",
            content: RowContent::Missing("no XDNA device", MissingStyle::Yellow)
        },
        |npu| MachineRow {
            label:   "Accelerator",
            content: RowContent::Value(format!("{} · {}", npu.device, npu.driver))
        }
    );
    let disk = info.disk.as_ref().map_or_else(
        || MachineRow {
            label:   "Disk",
            content: RowContent::Missing("not readable", MissingStyle::Yellow)
        },
        |disk| MachineRow {
            label:   "Disk",
            content: RowContent::Value(format!(
                "{} free of {}",
                gibibytes_text(disk.free),
                gibibytes_text(disk.total)
            ))
        }
    );
    let runtime = info.runtime.as_ref().map_or_else(
        || MachineRow {
            label:   "Runtime",
            content: RowContent::Missing("podman not found", MissingStyle::Yellow)
        },
        |runtime| MachineRow {
            label:   "Runtime",
            content: RowContent::Value(runtime.name.clone())
        }
    );
    vec![
        MachineRow {
            label:   "Processor",
            content: RowContent::Value(format!(
                "{} · {} threads",
                info.cpu.model, info.cpu.threads
            ))
        },
        MachineRow {
            label:   "Memory",
            content: RowContent::Value(format!(
                "{} total · {} free",
                gibibytes_text(info.memory.total),
                gibibytes_text(info.memory.available)
            ))
        },
        graphics,
        accelerator,
        disk,
        MachineRow {
            label:   "Kernel",
            content: RowContent::Value(info.kernel.release.clone())
        },
        runtime,
    ]
}

/// The machine as it stands, checked against what the engine needs.
///
/// # Arguments
///
/// * `models_dir` — where the weights live, when the configuration names one.
///
/// # Returns
///
/// The machine facts and the check result, ready for any of the reports.
#[must_use]
pub fn detect_and_check(models_dir: Option<&std::path::Path>) -> (MachineInfo, MachineCheck) {
    let info = detect(models_dir);
    let check = check(&info);
    (info, check)
}

/// Print what the machine is made of.
///
/// The table carries the machine rows; the processor row holds the model.
///
/// # Arguments
///
/// * `info` — what the machine is made of.
/// * `colors` — the colors of the terminal.
pub fn print_machine(info: &MachineInfo, colors: &ColorScheme) {
    use comfy_table::{Cell, Color, ContentArrangement, Table, presets};
    heading(colors, "Machine");
    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![
            Cell::new("PROPERTY")
                .fg(Color::Cyan)
                .add_attribute(comfy_table::Attribute::Bold),
            Cell::new("VALUE")
                .fg(Color::Cyan)
                .add_attribute(comfy_table::Attribute::Bold),
        ]);
    for row in machine_rows(info) {
        let value = match row.content {
            RowContent::Value(value) => Cell::new(value).fg(Color::White),
            RowContent::Missing(note, MissingStyle::Dim) => Cell::new(note).fg(Color::DarkGrey),
            RowContent::Missing(note, MissingStyle::Yellow) => Cell::new(note).fg(Color::Yellow)
        };
        table.add_row(vec![Cell::new(row.label).fg(Color::White), value]);
    }
    println!("{table}");
}

/// Print what the machine is made of as a flat list of fields.
///
/// The machine facts are key: value pairs, so they read better without the
/// table frames; the values keep their colors.
///
/// # Arguments
///
/// * `info` — what the machine is made of.
/// * `colors` — the colors of the terminal.
pub fn print_machine_flat(info: &MachineInfo, colors: &ColorScheme) {
    use crate::cli::output::field;
    heading(colors, "Machine");
    for row in machine_rows(info) {
        match row.content {
            RowContent::Value(value) => field(row.label, &value),
            RowContent::Missing(note, style) => {
                field(row.label, &colors.colorize(style.color_name(), note));
            }
        }
    }
}

/// Print one requirement with its mark and its fix.
///
/// # Arguments
///
/// * `requirement` — the requirement to print.
/// * `colors` — the colors of the terminal.
/// * `with_found` — whether the found value prints. The machine block above
///   already shows it, so the brief form prints the name and the fix only.
fn print_requirement(requirement: &Requirement, colors: &ColorScheme, with_found: bool) {
    let mark = match requirement.state {
        State::Met => colors.colorize("green", "●"),
        State::Warning => colors.colorize("yellow", "▲"),
        State::Missing => colors.colorize("red", "✖")
    };
    let found = if with_found {
        format!(" {}", requirement.found)
    } else {
        String::new()
    };
    println!("  {mark} {:<18}{found}", requirement.name);
    if let Some(fix) = &requirement.fix {
        println!("      {}", colors.colorize("dim", fix));
    }
}

/// Print whether the machine meets what the engine needs.
///
/// # Arguments
///
/// * `result` — the result of the check.
/// * `colors` — the colors of the terminal.
pub fn print_requirements(result: &MachineCheck, colors: &ColorScheme) {
    let state = if result.failures().is_empty() {
        colors.colorize("green", "● all requirements met")
    } else {
        unmet_heading(result, colors)
    };
    println!("{state}");
    for requirement in &result.requirements {
        print_requirement(requirement, colors, true);
    }
}

/// The heading that says how many requirements the machine does not meet.
///
/// # Arguments
///
/// * `result` — the result of the check.
/// * `colors` — the colors of the terminal.
fn unmet_heading(result: &MachineCheck, colors: &ColorScheme) -> String {
    let unmet = result.failures().len();
    colors.colorize(
        "yellow",
        &format!(
            "▲ {unmet} of {} requirements unmet",
            result.requirements.len()
        )
    )
}

/// Print the machine and the requirements in one block.
///
/// # Arguments
///
/// * `info` — what the machine is made of.
/// * `result` — the result of the check.
/// * `colors` — the colors of the terminal.
pub fn print_system(info: &MachineInfo, result: &MachineCheck, colors: &ColorScheme) {
    print_machine(info, colors);
    println!();
    print_requirements(result, colors);
}
