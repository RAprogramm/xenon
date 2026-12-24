// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The machine the NPU runs on: the gates that block it, the install that
//! clears them, and the probe of what the accelerator answers.

use crate::{
    cli::output::{field, info, scheme},
    config::Config,
    error::AppResult,
    npu::{
        FirmwareState, InstallNote, IommuState, ProbeOutcome, host_check, host_install,
        probe_npu_models
    },
    system::check::{PARAM_IOMMU, PARAM_IOMMU_OFF}
};

/// Probe the resident NPU models and print the measured rows.
pub async fn probe_cmd(config: &Config) -> AppResult<()> {
    match probe_npu_models(config).await? {
        ProbeOutcome::NoResident => {
            println!("The server holds no NPU model, so the accelerator is not loaded.");
            println!("`xenon model npu host-check` says what holds it back.");
        }
        ProbeOutcome::Rows(rows) => {
            println!("NPU — what the accelerator answers");
            println!();
            println!(
                "  {model:<26} {route:<26} {time:>9}  answer",
                model = "MODEL",
                route = "ROUTE",
                time = "TIME"
            );
            for row in rows {
                if row.route.is_empty() {
                    println!(
                        "  {model:<26} {route:<26} {time:>9}  {note}",
                        model = row.model,
                        route = "-",
                        time = "-",
                        note = row.note
                    );
                } else {
                    println!(
                        "  {model:<26} {route:<26} {elapsed:>7}ms  {note}",
                        model = row.model,
                        route = row.route,
                        elapsed = row.elapsed_ms,
                        note = row.note
                    );
                }
            }
        }
    }
    Ok(())
}

/// Check the host gates and print the report.
pub async fn host_check_cmd(config: &Config) -> AppResult<()> {
    let report = host_check(config).await?;
    let colors = scheme();
    println!("NPU — the gates of the machine");
    println!();
    let iommu = match report.iommu {
        IommuState::Off => colors.colorize(
            "red",
            &format!("{PARAM_IOMMU_OFF} is on the kernel command line — the driver cannot bind the NPU, remove it")
        ),
        IommuState::Passthrough => colors.colorize(
            "green",
            "passthrough — the NPU runs and the GPU pays no address translation"
        ),
        IommuState::Translated => colors.colorize(
            "green",
            "on (translated) — the NPU runs, the GPU pays for it"
        ),
        IommuState::Absent => colors.colorize("red", "off and no groups — the NPU cannot run")
    };
    field("IOMMU", &iommu);
    field(
        "Device",
        &report.device.as_ref().map_or_else(
            || colors.colorize("red", "/dev/accel/accel0 is missing"),
            |path| colors.colorize("green", &path.to_string_lossy())
        )
    );
    let firmware = match report.firmware {
        FirmwareState::Missing => colors.colorize("red", "missing — install linux-firmware"),
        FirmwareState::Empty => colors.colorize(
            "red",
            "empty — /lib/firmware/amdnpu holds no firmware, install linux-firmware"
        ),
        FirmwareState::Present(count) => colors.colorize(
            "green",
            &format!("present — {count} files under /lib/firmware/amdnpu")
        )
    };
    field("Firmware", &firmware);
    let clock = match report.clock {
        None => colors.colorize("red", "no control under /sys/class/drm"),
        Some(top) if top.held => colors.colorize("green", &format!("held at {} MHz", top.mhz)),
        Some(top) => {
            let perf = report
                .performance
                .as_deref()
                .filter(|perf| !perf.is_empty())
                .unwrap_or("unknown")
                .to_string();
            colors.colorize(
                "yellow",
                &format!(
                    "{perf}, top level {} MHz not marked — the GPU and the NPU together need it held, or the server refuses to load the NPU model",
                    top.mhz
                )
            )
        }
    };
    field("Fabric clock", &clock);
    println!();
    if report.model_ids.is_empty() {
        println!("HALOGEN_NPU_MODELS names no NPU model yet.");
    } else {
        println!(
            "HALOGEN_NPU_MODELS names: {} ({} GiB of host memory, on top of the big model)",
            report.model_ids.join(", "),
            report.total_pinned_gib
        );
    }
    if !report.gates_clear() {
        println!();
        println!("To clear the gates: sudo xenon model npu host-install");
        println!("Without sudo: pkexec xenon model npu host-install");
    }
    Ok(())
}

/// Install the host gates and print the report.
pub async fn host_install_cmd() -> AppResult<()> {
    let report = host_install().await?;
    println!("NPU — the gates of the machine");
    println!();
    info("  The kernel command line");
    if !report.iommu_changed {
        println!(
            "  No systemd-boot, grubby or grub config was found — set {PARAM_IOMMU} by hand before rebooting"
        );
    }
    for note in &report.notes {
        match note {
            InstallNote::Done(text) => println!("{text}"),
            InstallNote::Warning(text) => eprintln!("{text}")
        }
    }
    info("  The fabric clock unit");
    for line in &report.clock_status {
        println!("{line}");
    }
    println!();
    println!("The gates are set. Restart the machine, then run `xenon model npu host-check`.");
    field(
        "Next",
        "`xenon model npu probe` measures what the NPU answers"
    );
    Ok(())
}
