// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The gates of the machine: IOMMU state and firmware report.

use std::{
    fs::{read_dir, read_to_string},
    path::PathBuf
};

use super::firmware::{
    FclkLevel, FirmwareState, fabric_clock_performance, fabric_clock_top, firmware_state
};
use crate::{
    config::Config,
    error::AppResult,
    npu::{configured_npu_ids, load_manifest},
    registry::npu::{NpuDevice, npu_dir},
    system::check::{cmdline_hides_npu, is_passthrough}
};

/// What the host gates report for the NPU.
#[derive(Debug)]
pub struct HostCheckReport {
    /// The IOMMU mode the kernel runs in.
    pub iommu:            IommuState,
    /// The accelerator device found on the machine.
    pub device:           Option<PathBuf>,
    /// The firmware files under `/lib/firmware/amdnpu`.
    pub firmware:         FirmwareState,
    /// The highest fabric clock level, when the control exists.
    pub clock:            Option<FclkLevel>,
    /// The performance level the cards report.
    pub performance:      Option<String>,
    /// The model ids `HALOGEN_NPU_MODELS` names.
    pub model_ids:        Vec<String>,
    /// The host memory the named models pin, in gibibytes.
    pub total_pinned_gib: u64
}

impl HostCheckReport {
    /// Whether the IOMMU and clock gates let the NPU driver bind.
    #[must_use]
    pub fn gates_clear(&self) -> bool {
        self.iommu.cleared() && self.clock.is_some_and(|top| top.held)
    }
}

/// Check host gates for NPU.
///
/// # Arguments
///
/// * `config` — the loaded configuration holding the NPU device and model ids.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn host_check(config: &Config) -> AppResult<HostCheckReport> {
    let iommu = iommu_state()?;
    let model_ids = configured_npu_ids(config);
    let total_pinned_gib = if model_ids.is_empty() {
        0
    } else {
        load_manifest(config).await.ok().map_or(0, |manifest| {
            manifest.total_pinned_gib(&model_ids, &npu_dir())
        })
    };
    Ok(HostCheckReport {
        iommu,
        device: NpuDevice::resolve().map(|device| device.path),
        firmware: firmware_state(),
        clock: fabric_clock_top(),
        performance: fabric_clock_performance(),
        model_ids,
        total_pinned_gib
    })
}

/// The state the IOMMU the NPU driver needs is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IommuState {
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
    #[must_use]
    pub const fn cleared(self) -> bool {
        matches!(self, Self::Passthrough | Self::Translated)
    }
}

/// The state the IOMMU is in.
///
/// # Errors
///
/// Returns an error when the kernel command line cannot be read.
fn iommu_state() -> AppResult<IommuState> {
    let cmdline = read_to_string("/proc/cmdline")?;
    if cmdline_hides_npu(&cmdline) {
        Ok(IommuState::Off)
    } else if cmdline.split_whitespace().any(is_passthrough) {
        Ok(IommuState::Passthrough)
    } else if std::path::Path::new("/sys/kernel/iommu_groups").exists()
        && read_dir("/sys/kernel/iommu_groups")?.next().is_some()
    {
        Ok(IommuState::Translated)
    } else {
        Ok(IommuState::Absent)
    }
}
