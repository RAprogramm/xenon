// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The report of the machine, printed before anything else.
//!
//! The report has two parts: what the machine is made of, and whether it
//! meets what the engine needs. Both are read at the moment of the check, so
//! the numbers are the ones of the machine that runs the command.

use crate::{
    cli::output::{ColorScheme, field},
    system::{
        check::{MachineCheck, Requirement, State},
        machine::MachineInfo
    }
};

/// The gigabytes of a number of bytes.
const fn gibibytes(bytes: u64) -> u64 {
    bytes / (1024 * 1024 * 1024)
}

/// The gibibytes of a number of bytes, for the user to read.
fn gibibytes_text(bytes: u64) -> String {
    format!("{} GiB", gibibytes(bytes))
}

/// Print what the machine is made of.
///
/// # Arguments
///
/// * `info` — what the machine is made of.
/// * `colors` — the colors of the terminal.
pub fn print_machine(info: &MachineInfo, colors: &ColorScheme) {
    println!("Machine — {}", colors.colorize("bold", &info.cpu.model));
    field("Processor", &format!("{} threads", info.cpu.threads));
    field(
        "Memory",
        &format!(
            "{} total · {} free",
            gibibytes_text(info.memory.total),
            gibibytes_text(info.memory.available)
        )
    );

    match &info.gpu {
        Some(gpu) => field(
            "Graphics",
            &format!(
                "{} · {} unified · {}",
                gpu.name,
                gibibytes_text(gpu.gtt_total),
                gpu.driver
            )
        ),
        None => field("Graphics", &colors.colorize("yellow", "no card found"))
    }

    match &info.npu {
        Some(npu) => field("Accelerator", &format!("{} · {}", npu.device, npu.driver)),
        None => field("Accelerator", &colors.colorize("yellow", "no XDNA device"))
    }

    match &info.disk {
        Some(disk) => field(
            "Disk",
            &format!(
                "{} free of {} · {}",
                gibibytes_text(disk.free),
                gibibytes_text(disk.total),
                disk.path
            )
        ),
        None => field("Disk", &colors.colorize("yellow", "not readable"))
    }

    field("Kernel", &info.kernel.release);

    match &info.runtime {
        Some(runtime) => field("Runtime", &runtime.name),
        None => field("Runtime", &colors.colorize("yellow", "podman not found"))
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
        State::Met => colors.colorize("green", "✓"),
        State::Warning => colors.colorize("yellow", "!"),
        State::Missing => colors.colorize("red", "✗")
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
    let met = result
        .requirements
        .iter()
        .filter(|requirement| requirement.state == State::Met)
        .count();

    let heading = if result.ready() {
        colors.colorize(
            "green",
            &format!("Requirements — {met} of {} met", result.requirements.len())
        )
    } else {
        colors.colorize(
            "yellow",
            &format!("Requirements — {met} of {} met", result.requirements.len())
        )
    };
    println!("{heading}");

    for requirement in &result.requirements {
        print_requirement(requirement, colors, true);
    }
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
    let unmet: Vec<&Requirement> = result
        .requirements
        .iter()
        .filter(|requirement| requirement.state != State::Met)
        .collect();

    if unmet.is_empty() {
        return false;
    }

    let heading = colors.colorize(
        "yellow",
        &format!(
            "Needs attention — {} of {} requirements unmet",
            unmet.len(),
            result.requirements.len()
        )
    );
    println!("{heading}");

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
