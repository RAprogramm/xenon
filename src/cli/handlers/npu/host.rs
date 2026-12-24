// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The machine the NPU runs on: the gates that block it, the install that
//! clears them, and the probe of what the accelerator answers.

use std::io::{BufWriter, Write, stderr, stdout};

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
    let outcome = probe_npu_models(config).await?;
    let mut out = BufWriter::new(stdout().lock());
    match outcome {
        ProbeOutcome::NoResident => {
            let _ = out
                .write_all(b"The server holds no NPU model, so the accelerator is not loaded.\n");
            let _ = out.write_all(b"`xenon model npu host-check` says what holds it back.\n");
        }
        ProbeOutcome::Rows(rows) => {
            let _ = out.write_all("NPU — what the accelerator answers\n\n".as_bytes());
            let _ = writeln!(
                out,
                "  {model:<26} {route:<26} {time:>9}  answer",
                model = "MODEL",
                route = "ROUTE",
                time = "TIME"
            );
            for row in rows {
                if row.route.is_empty() {
                    let _ = writeln!(
                        out,
                        "  {model:<26} {route:<26} {time:>9}  {note}",
                        model = row.model,
                        route = "-",
                        time = "-",
                        note = row.note
                    );
                } else {
                    let _ = writeln!(
                        out,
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
    let _ = out.flush();
    Ok(())
}

/// Check the host gates and print the report.
pub async fn host_check_cmd(config: &Config) -> AppResult<()> {
    let report = host_check(config).await?;
    let colors = scheme();
    let mut out = stdout().lock();
    let _ = out.write_all("NPU — the gates of the machine\n\n".as_bytes());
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
    let _ = out.write_all(b"\n");
    if report.model_ids.is_empty() {
        let _ = out.write_all(b"HALOGEN_NPU_MODELS names no NPU model yet.\n");
    } else {
        let _ = writeln!(
            out,
            "HALOGEN_NPU_MODELS names: {} ({} GiB of host memory, on top of the big model)",
            report.model_ids.join(", "),
            report.total_pinned_gib
        );
    }
    if !report.gates_clear() {
        let _ = out.write_all(b"\n");
        let _ = out.write_all(b"To clear the gates: sudo xenon model npu host-install\n");
        let _ = out.write_all(b"Without sudo: pkexec xenon model npu host-install\n");
    }
    Ok(())
}

/// Install the host gates and print the report.
pub async fn host_install_cmd() -> AppResult<()> {
    let report = host_install().await?;
    let mut out = BufWriter::new(stdout().lock());
    let mut err = stderr().lock();
    let _ = out.write_all("NPU — the gates of the machine\n\n".as_bytes());
    let _ = out.flush();
    info("  The kernel command line");
    if !report.iommu_changed {
        let _ = writeln!(
            out,
            "  No systemd-boot, grubby or grub config was found — set {PARAM_IOMMU} by hand before rebooting"
        );
    }
    for note in &report.notes {
        match note {
            InstallNote::Done(text) => {
                let _ = writeln!(out, "{text}");
            }
            InstallNote::Warning(text) => {
                let _ = out.flush();
                let _ = writeln!(err, "{text}");
            }
        }
    }
    let _ = out.flush();
    info("  The fabric clock unit");
    for line in &report.clock_status {
        let _ = writeln!(out, "{line}");
    }
    let _ = out.write_all(b"\n");
    let _ = out.write_all(
        "The gates are set. Restart the machine, then run `xenon model npu host-check`.\n"
            .as_bytes()
    );
    let _ = out.flush();
    field(
        "Next",
        "`xenon model npu probe` measures what the NPU answers"
    );
    Ok(())
}
