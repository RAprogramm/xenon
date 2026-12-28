// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What the engine needs from the machine, and whether the machine gives it.
//!
//! The wrapper is written for one machine class: Strix Halo, the AMD Ryzen
//! AI Max with the Radeon graphics and the XDNA accelerator. Every
//! requirement is checked before the engine starts, and every failed
//! requirement names the way to fix it.

use crate::cli::output::{info as note, warn};
mod device;
mod model;
mod params;
mod requirements;

use device::access_requirement;
pub use device::{DeviceAccess, device_access};
pub use model::{MachineCheck, Requirement, State};
pub use params::{
    KERNEL_PARAMETERS, MINIMUM_KERNEL, PARAM_GTT_SIZE, PARAM_IOMMU, PARAM_IOMMU_OFF, PARAM_TTM,
    cmdline_has_gtt, cmdline_has_passthrough, cmdline_has_ttm, cmdline_hides_npu, is_passthrough,
    kernel_ok, kernel_version
};
use requirements::{
    accelerator_requirement, graphics_requirement, kernel_requirement, memory_requirement,
    parameters_requirement, processor_requirement, runtime_requirement
};

use crate::{
    error::{AppError, AppResult},
    system::machine::MachineInfo
};

/// Check the machine against what the engine needs.
///
/// # Arguments
///
/// * `info` — what the machine is made of.
/// * `access` — what the user reaches on the graphics devices.
///
/// # Returns
///
/// Every requirement and its state.
#[must_use]
pub fn check(info: &MachineInfo, access: DeviceAccess) -> MachineCheck {
    let requirements = vec![
        processor_requirement(info),
        memory_requirement(info),
        graphics_requirement(info),
        accelerator_requirement(info),
        kernel_requirement(info),
        parameters_requirement(info),
        access_requirement(access),
        runtime_requirement(info),
    ];
    MachineCheck {
        requirements
    }
}

/// Check the machine and stop when it cannot run the engine.
///
/// The engine is written for one machine class, so the machine is checked
/// before it starts. A missing requirement is named with the way to fix it.
///
/// # Arguments
///
/// * `info` — what the machine is made of.
///
/// # Errors
///
/// Returns an error when the machine misses a requirement the engine needs.
pub fn enforce(info: &MachineInfo) -> AppResult<()> {
    let result = check(info, device_access());
    if result.ready() {
        return Ok(());
    }
    let missing: Vec<&Requirement> = result
        .requirements
        .iter()
        .filter(|requirement| requirement.state == State::Missing)
        .collect();
    warn("This machine cannot run Halogen Flash yet:");
    for requirement in &missing {
        warn(&format!("  {} — {}", requirement.name, requirement.found));
        if let Some(fix) = &requirement.fix {
            note(&format!("    {fix}"));
        }
    }
    note("Run `xenon system` for the full report.");
    Err(AppError::Generic {
        message: format!(
            "{} requirement(s) are missing — run `xenon system`",
            missing.len()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::machine::{
        CpuInfo, DiskInfo, GpuInfo, KernelInfo, MemoryInfo, NpuInfo, RuntimeInfo
    };

    fn full_access() -> DeviceAccess {
        DeviceAccess {
            kfd:    true,
            render: true
        }
    }

    fn machine() -> MachineInfo {
        MachineInfo {
            cpu:     CpuInfo {
                model:   "AMD Ryzen AI Max+ 395 w/ Radeon 8060S".to_string(),
                threads: 16
            },
            memory:  MemoryInfo {
                total:     128 * 1024 * 1024 * 1024,
                available: 100 * 1024 * 1024 * 1024,
                swap:      0
            },
            gpu:     Some(GpuInfo {
                name:       "Radeon 8060S".to_string(),
                vram_total: 2 * 1024 * 1024 * 1024,
                vram_used:  0,
                gtt_total:  120 * 1024 * 1024 * 1024,
                driver:     "amdgpu".to_string()
            }),
            npu:     Some(NpuInfo {
                device: "/dev/accel/accel0".to_string(),
                driver: "xdna".to_string()
            }),
            disk:    Some(DiskInfo {
                path:  "/models".to_string(),
                free:  1024 * 1024 * 1024 * 1024,
                total: 2048 * 1024 * 1024 * 1024
            }),
            kernel:  KernelInfo {
                release:    "7.0.0-rc5".to_string(),
                parameters: vec![
                    "iommu.passthrough=1".to_string(),
                    "ttm.pages_limit=31457280".to_string(),
                    "amdgpu.gttsize=122880".to_string(),
                ]
            },
            runtime: Some(RuntimeInfo {
                name: "podman version 5.4.0".to_string()
            })
        }
    }

    #[test]
    fn a_ready_machine_meets_every_requirement() {
        let result = check(&machine(), full_access());
        assert!(result.ready());
        assert!(result.failures().is_empty());
    }

    #[test]
    fn missing_device_access_blocks_the_engine() {
        let result = check(
            &machine(),
            DeviceAccess {
                kfd:    false,
                render: true
            }
        );
        assert!(!result.ready());
        assert!(
            result
                .failures()
                .iter()
                .any(|requirement| requirement.name == "Device access")
        );
    }

    #[test]
    fn a_small_memory_blocks_the_engine() {
        let mut info = machine();
        info.memory.total = 8 * 1024 * 1024 * 1024;
        let result = check(&info, full_access());
        assert!(!result.ready());
        assert!(
            result
                .failures()
                .iter()
                .any(|requirement| requirement.name == "Memory")
        );
    }

    #[test]
    fn an_old_kernel_blocks_the_engine() {
        let mut info = machine();
        info.kernel.release = "6.12.0".to_string();
        let result = check(&info, full_access());
        assert!(!result.ready());
        assert!(
            result
                .failures()
                .iter()
                .any(|requirement| requirement.name == "Kernel")
        );
    }

    #[test]
    fn a_missing_accelerator_is_only_a_warning() {
        let mut info = machine();
        info.npu = None;
        let result = check(&info, full_access());
        assert!(result.ready());
        assert!(
            result
                .failures()
                .iter()
                .any(|requirement| requirement.name == "Accelerator")
        );
    }
}
