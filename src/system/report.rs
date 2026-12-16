// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The report of the machine, printed before anything else.
//!
//! The report has two parts: what the machine is made of, and whether it
//! meets what the engine needs. Both are read at the moment of the check, so
//! the numbers are the ones of the machine that runs the command.

use crate::{
    cli::output::ColorScheme,
    registry::gibibytes,
    system::{
        check::{MachineCheck, Requirement, State},
        machine::MachineInfo,
    },
};

/// The gibibytes of a number of bytes, for the user to read.
fn gibibytes_text(bytes: u64) -> String {
    format!("{} GiB", gibibytes(bytes))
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
    let info = crate::system::machine::detect(models_dir);
    let check = crate::system::check::check(&info);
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

    println!("{}", colors.colorize("bold", "Machine"));

    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED)
        .set_content_arrangement(ContentArrangement::Dynamic);

    let dim = |text: &str| Cell::new(text).fg(Color::DarkGrey);
    let row = |table: &mut Table, label: &str, value: Cell| {
        table.add_row(vec![Cell::new(label), value]);
    };

    row(
        &mut table,
        "Processor",
        Cell::new(format!("{} · {} threads", info.cpu.model, info.cpu.threads)),
    );
    row(
        &mut table,
        "Memory",
        Cell::new(format!(
            "{} total · {} free",
            gibibytes_text(info.memory.total),
            gibibytes_text(info.memory.available)
        )),
    );

    match &info.gpu {
        Some(gpu) => row(
            &mut table,
            "Graphics",
            Cell::new(format!(
                "{} · {} unified · {}",
                gpu.name,
                gibibytes_text(gpu.gtt_total),
                gpu.driver
            )),
        ),
        None => row(&mut table, "Graphics", dim("no card found")),
    }

    match &info.npu {
        Some(npu) => row(
            &mut table,
            "Accelerator",
            Cell::new(format!("{} · {}", npu.device, npu.driver)),
        ),
        None => row(
            &mut table,
            "Accelerator",
            Cell::new("no XDNA device").fg(Color::Yellow),
        ),
    }

    match &info.disk {
        Some(disk) => row(
            &mut table,
            "Disk",
            Cell::new(format!(
                "{} free of {}",
                gibibytes_text(disk.free),
                gibibytes_text(disk.total)
            )),
        ),
        None => row(
            &mut table,
            "Disk",
            Cell::new("not readable").fg(Color::Yellow),
        ),
    }

    row(&mut table, "Kernel", Cell::new(&info.kernel.release));

    match &info.runtime {
        Some(runtime) => row(&mut table, "Runtime", Cell::new(&runtime.name)),
        None => row(
            &mut table,
            "Runtime",
            Cell::new("podman not found").fg(Color::Yellow),
        ),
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

    println!("{}", colors.colorize("bold", "Machine"));

    field(
        "Processor",
        &format!("{} · {} threads", info.cpu.model, info.cpu.threads),
    );
    field(
        "Memory",
        &format!(
            "{} total · {} free",
            gibibytes_text(info.memory.total),
            gibibytes_text(info.memory.available)
        ),
    );

    match &info.gpu {
        Some(gpu) => field(
            "Graphics",
            &format!(
                "{} · {} unified · {}",
                gpu.name,
                gibibytes_text(gpu.gtt_total),
                gpu.driver
            ),
        ),
        None => field("Graphics", &colors.colorize("yellow", "no card found")),
    }

    match &info.npu {
        Some(npu) => field("Accelerator", &format!("{} · {}", npu.device, npu.driver)),
        None => field("Accelerator", &colors.colorize("yellow", "no XDNA device")),
    }

    match &info.disk {
        Some(disk) => field(
            "Disk",
            &format!(
                "{} free of {}",
                gibibytes_text(disk.free),
                gibibytes_text(disk.total)
            ),
        ),
        None => field("Disk", &colors.colorize("yellow", "not readable")),
    }

    field("Kernel", &info.kernel.release);

    match &info.runtime {
        Some(runtime) => field("Runtime", &runtime.name),
        None => field("Runtime", &colors.colorize("yellow", "podman not found")),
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
        State::Missing => colors.colorize("red", "✖"),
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
        ),
    )
}

/// Print the requirements the machine does not meet.
///
/// The machine is the news of the report; the requirements that are not met
/// are what the user has to act on, so they come with the way to fix them.
///
/// # Arguments
///
/// * `result` — the result of the check.
/// * `colors` — the colors of the terminal.
///
/// # Returns
///
/// `true` when a requirement was not met and the block was printed.
#[must_use]
pub fn print_unmet(result: &MachineCheck, colors: &ColorScheme) -> bool {
    let unmet = result.failures();

    if unmet.is_empty() {
        return false;
    }

    println!("{}", unmet_heading(result, colors));

    for requirement in unmet {
        print_requirement(requirement, colors, true);
    }

    true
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
