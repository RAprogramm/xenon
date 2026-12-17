// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The gates of the machine: IOMMU state and firmware report.

use super::firmware::{fabric_clock_top, print_fabric_clock, print_firmware};
use crate::{
    config::Config,
    error::AppResult,
    npu::load_manifest,
    registry::npu::npu_dir,
    system::check::{PARAM_IOMMU_OFF, is_passthrough}
};

/// Check host gates for NPU.
///
/// # Arguments
///
/// * `config` — the loaded configuration holding the NPU device and model ids.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn host_check(config: &Config) -> AppResult<()> {
    use crate::cli::output::{field, scheme};
    let colors = scheme();

    println!("NPU — the gates of the machine");
    println!();

    let iommu = iommu_state()?;
    field("IOMMU", &iommu_display(iommu, colors));

    match crate::registry::npu::NpuDevice::from_env()
        .or_else(crate::registry::npu::NpuDevice::detect)
    {
        Some(device) => {
            let path = device.path.to_string_lossy();
            field("Device", &colors.colorize("green", &path));
        }
        None => field(
            "Device",
            &colors.colorize("red", "/dev/accel/accel0 is missing")
        )
    }

    print_firmware();
    let clock = fabric_clock_top();
    print_fabric_clock(clock);

    println!();

    let model_ids = crate::npu::configured_npu_ids(config);
    if model_ids.is_empty() {
        println!("HALOGEN_NPU_MODELS names no NPU model yet.");
    } else {
        let manifest = load_manifest(config).await.ok();
        let total_gib = manifest.as_ref().map_or(0, |manifest| {
            manifest.total_pinned_gib(&model_ids, &npu_dir())
        });
        println!(
            "HALOGEN_NPU_MODELS names: {} ({total_gib} GiB of host memory, on top of the big model)",
            model_ids.join(", ")
        );
    }

    let gates_clear = iommu.cleared() && clock.is_some_and(|top| top.held);
    if !gates_clear {
        println!();
        println!("To clear the gates: sudo xenon npu host-install");
        println!("Without sudo: pkexec xenon npu host-install");
    }

    Ok(())
}

/// The state the IOMMU the NPU driver needs is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IommuState {
    /// The kernel turns the AMD IOMMU off entirely.
    Off,
    /// The IOMMU runs in passthrough mode.
    Passthrough,
    /// The IOMMU runs in translated mode.
    Translated,
    /// The machine reports no IOMMU groups at all.
    Absent
}

impl IommuState {
    /// Whether the state lets the NPU driver bind its device.
    const fn cleared(self) -> bool {
        matches!(self, Self::Passthrough | Self::Translated)
    }
}

/// The state the IOMMU is in.
///
/// # Errors
///
/// Returns an error when the kernel command line cannot be read.
fn iommu_state() -> AppResult<IommuState> {
    let cmdline = std::fs::read_to_string("/proc/cmdline")?;

    if cmdline.contains(PARAM_IOMMU_OFF) {
        Ok(IommuState::Off)
    } else if cmdline.split_whitespace().any(is_passthrough) {
        Ok(IommuState::Passthrough)
    } else if std::path::Path::new("/sys/kernel/iommu_groups").exists()
        && std::fs::read_dir("/sys/kernel/iommu_groups")?
            .next()
            .is_some()
    {
        Ok(IommuState::Translated)
    } else {
        Ok(IommuState::Absent)
    }
}

/// The line the IOMMU state prints as.
fn iommu_display(state: IommuState, colors: &crate::cli::output::ColorScheme) -> String {
    match state {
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
        IommuState::Absent => {
            colors.colorize("red", "off and no groups — the NPU cannot run")
        }
    }
}
