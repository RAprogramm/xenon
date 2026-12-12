// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! What the engine needs from the machine, and whether the machine gives it.
//!
//! The wrapper is written for one machine class: Strix Halo, the AMD Ryzen
//! AI Max with the Radeon graphics and the XDNA accelerator. Every
//! requirement is checked before the engine starts, and every failed
//! requirement names the way to fix it.

use crate::{
    error::{AppError, AppResult},
    registry::gibibytes,
    system::machine::MachineInfo
};

/// The state of one requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The machine meets the requirement.
    Met,
    /// The machine does not meet it, and the engine will not work without it.
    Missing,
    /// The engine works, but the machine is not set the way it should be.
    Warning
}

/// One requirement of the machine.
#[derive(Debug, Clone)]
pub struct Requirement {
    /// What the requirement is.
    pub name:  &'static str,
    /// What the machine offers.
    pub found: String,
    /// The state of the requirement.
    pub state: State,
    /// What to do when the requirement is not met.
    pub fix:   Option<String>
}

/// The result of the check.
#[derive(Debug, Clone)]
pub struct MachineCheck {
    /// Every requirement, in the order they were checked.
    pub requirements: Vec<Requirement>
}

/// The memory the machine needs to run the engine at all.
const MINIMUM_MEMORY_GIB: u64 = 32;

/// The memory the machine needs to run the big model.
const LARGE_MODEL_MEMORY_GIB: u64 = 96;

/// The smallest kernel the engine runs on.
/// The kernel the wrapper needs, major and minor.
pub const MINIMUM_KERNEL: (u32, u32) = (7, 0);

/// The kernel parameter that passes the accelerator through the IOMMU.
pub const PARAM_IOMMU: &str = "iommu.passthrough=1";
/// The kernel parameter that hides the accelerator from its driver.
pub const PARAM_IOMMU_OFF: &str = "amd_iommu=off";
/// The kernel parameter that caps the TTM pool at 120 GiB on a 128 GB machine.
pub const PARAM_TTM: &str = "ttm.pages_limit=31457280";
/// The kernel parameter that sizes the GTT window at 120 GiB.
pub const PARAM_GTT_SIZE: &str = "amdgpu.gttsize=122880";

/// The kernel parameters the machine report reads from the command line.
///
/// The passthrough reaches the kernel in three spellings, and every one of
/// them means the same to the engine, so all three are read.
pub const KERNEL_PARAMETERS: [&str; 6] = [
    PARAM_IOMMU,
    "iommu=pt",
    "iommu=passthrough",
    "amd_iommu",
    "ttm.pages_limit",
    "amdgpu.gttsize"
];

/// Whether one kernel parameter passes the accelerator through the IOMMU.
#[must_use]
pub fn is_passthrough(parameter: &str) -> bool {
    parameter.starts_with(PARAM_IOMMU)
        || parameter.starts_with("iommu=pt")
        || parameter.starts_with("iommu=passthrough")
}

/// The version of a kernel release.
///
/// # Arguments
///
/// * `release` — the release the kernel reports, for example `7.0.0-rc5`.
///
/// # Returns
///
/// The major and the minor number, when the release carries them.
/// The major and minor of a kernel release string like `7.1.2-1-foo`.
#[must_use]
pub fn kernel_version(release: &str) -> Option<(u32, u32)> {
    let mut parts = release.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.split('-').next()?.parse::<u32>().ok()?;
    Some((major, minor))
}

/// Whether the processor is the one the wrapper is written for.
fn processor_requirement(info: &MachineInfo) -> Requirement {
    let model = info.cpu.model.clone();
    let found = format!("{} ({} threads)", model, info.cpu.threads);
    let wanted = model.to_lowercase().contains("ryzen ai max");

    if wanted {
        return Requirement {
            name: "Processor",
            found,
            state: State::Met,
            fix: None
        };
    }

    Requirement {
        name: "Processor",
        found,
        state: State::Warning,
        fix: Some(
            "the wrapper is written for AMD Ryzen AI Max (Strix Halo); other AMD processors run, but the tuning does not fit them"
                .to_string(),
        ),
    }
}

/// The memory the machine offers.
fn memory_requirement(info: &MachineInfo) -> Requirement {
    let total = gibibytes(info.memory.total);
    let found = format!("{total} GiB");

    if total < MINIMUM_MEMORY_GIB {
        return Requirement {
            name: "Memory",
            found,
            state: State::Missing,
            fix: Some(format!(
                "the engine needs at least {MINIMUM_MEMORY_GIB} GiB of memory; the big model wants {LARGE_MODEL_MEMORY_GIB} GiB"
            ))
        };
    }

    let state = if total < LARGE_MODEL_MEMORY_GIB {
        State::Warning
    } else {
        State::Met
    };
    let fix = if state == State::Warning {
        Some(format!(
            "the big model wants {LARGE_MODEL_MEMORY_GIB} GiB of memory; the NPU models fit in what this machine has"
        ))
    } else {
        None
    };

    Requirement {
        name: "Memory",
        found,
        state,
        fix
    }
}

/// The graphics processor the engine runs on.
fn graphics_requirement(info: &MachineInfo) -> Requirement {
    let Some(gpu) = &info.gpu else {
        return Requirement {
            name:  "Graphics",
            found: "no card found".to_string(),
            state: State::Missing,
            fix:   Some("the engine needs an AMD card with the amdgpu driver".to_string())
        };
    };

    let unified = gibibytes(gpu.gtt_total);
    let found = format!("{} · {unified} GiB unified", gpu.name);
    let state = if gpu.driver != "amdgpu" {
        State::Missing
    } else if unified < LARGE_MODEL_MEMORY_GIB {
        State::Warning
    } else {
        State::Met
    };
    let fix = match state {
        State::Met => None,
        State::Missing => Some(format!(
            "the card runs on the {} driver; the engine needs amdgpu",
            gpu.driver
        )),
        State::Warning => Some(format!(
            "the engine maps the model into the unified memory; add {PARAM_GTT_SIZE} to the kernel command line for {LARGE_MODEL_MEMORY_GIB} GiB"
        ))
    };

    Requirement {
        name: "Graphics",
        found,
        state,
        fix
    }
}

/// The accelerator the small models run on.
fn accelerator_requirement(info: &MachineInfo) -> Requirement {
    info.npu.as_ref().map_or_else(
        || {
            let hides = info
                .kernel
                .parameters
                .iter()
                .any(|item| item.starts_with(PARAM_IOMMU_OFF));
            let fix = if hides {
                format!(
                    "{PARAM_IOMMU_OFF} hides the accelerator from its driver; remove it from the kernel command line and reboot"
                )
            } else {
                format!(
                    "the small models need the XDNA accelerator; add {PARAM_IOMMU} to the kernel command line"
                )
            };

            Requirement {
                name: "Accelerator",
                found: "no XDNA device".to_string(),
                state: State::Warning,
                fix: Some(fix),
            }
        },
        |npu| Requirement {
            name: "Accelerator",
            found: format!("{} ({})", npu.device, npu.driver),
            state: State::Met,
            fix: None,
        },
    )
}

/// The kernel the engine runs on.
fn kernel_requirement(info: &MachineInfo) -> Requirement {
    let release = info.kernel.release.clone();
    let found = release.clone();

    match kernel_version(&release) {
        Some((major, minor))
            if major > MINIMUM_KERNEL.0
                || (major == MINIMUM_KERNEL.0 && minor >= MINIMUM_KERNEL.1) =>
        {
            Requirement {
                name: "Kernel",
                found,
                state: State::Met,
                fix: None
            }
        }
        Some(_) => Requirement {
            name: "Kernel",
            found,
            state: State::Missing,
            fix: Some(format!(
                "the engine needs kernel {}.{}+ for the read-only checkpoint registration",
                MINIMUM_KERNEL.0, MINIMUM_KERNEL.1
            ))
        },
        None => Requirement {
            name: "Kernel",
            found,
            state: State::Missing,
            fix: Some("the kernel release could not be read".to_string())
        }
    }
}

/// The kernel parameters the engine asks for.
fn parameters_requirement(info: &MachineInfo) -> Requirement {
    let parameters = &info.kernel.parameters;
    let found = if parameters.is_empty() {
        "none".to_string()
    } else {
        parameters.join(" ")
    };

    let has_passthrough = parameters.iter().any(|item| is_passthrough(item));
    let has_gtt = parameters
        .iter()
        .any(|item| item.starts_with("ttm.pages_limit="))
        && parameters
            .iter()
            .any(|item| item.starts_with("amdgpu.gttsize="));
    let hides_npu = parameters
        .iter()
        .any(|item| item.starts_with(PARAM_IOMMU_OFF));

    let mut missing: Vec<String> = Vec::new();
    if !has_passthrough {
        missing.push(PARAM_IOMMU.to_string());
    }
    if !has_gtt {
        missing.push(format!("{PARAM_TTM} {PARAM_GTT_SIZE}"));
    }

    if hides_npu {
        return Requirement {
            name: "Kernel parameters",
            found,
            state: State::Warning,
            fix: Some(format!(
                "{PARAM_IOMMU_OFF} hides the accelerator from its driver; remove it from the kernel command line and reboot"
            )),
        };
    }

    if missing.is_empty() {
        return Requirement {
            name: "Kernel parameters",
            found,
            state: State::Met,
            fix: None
        };
    }

    Requirement {
        name: "Kernel parameters",
        found,
        state: State::Warning,
        fix: Some(format!(
            "add {} to the kernel command line and reboot",
            missing.join(" ")
        ))
    }
}

/// The container runtime the engine runs in.
fn runtime_requirement(info: &MachineInfo) -> Requirement {
    info.runtime.as_ref().map_or_else(
        || Requirement {
            name:  "Runtime",
            found: "podman not found".to_string(),
            state: State::Missing,
            fix:   Some("the engine runs in a podman container; install podman".to_string())
        },
        |runtime| Requirement {
            name:  "Runtime",
            found: runtime.name.clone(),
            state: State::Met,
            fix:   None
        }
    )
}

/// What the user reaches on the graphics devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceAccess {
    /// `/dev/kfd` opens for reading and writing.
    pub kfd:    bool,
    /// A `/dev/dri/render*` node opens for reading and writing.
    pub render: bool
}

impl DeviceAccess {
    /// Whether the user reaches both devices.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.kfd && self.render
    }
}

/// Whether one device node opens for reading and writing.
fn node_writable(path: &std::path::Path) -> bool {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .is_ok()
}

/// What the user reaches on the graphics devices.
///
/// The answer comes from opening the nodes, not from group names: the
/// groups differ between distributions, and the open either works or it
/// does not.
#[must_use]
pub fn device_access() -> DeviceAccess {
    let kfd = node_writable(std::path::Path::new("/dev/kfd"));
    let render = std::path::Path::new("/dev/dri")
        .read_dir()
        .is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry.file_name().to_string_lossy().starts_with("render")
                    && node_writable(&entry.path())
            })
        });

    DeviceAccess {
        kfd,
        render
    }
}

/// The access to the graphics devices.
fn access_requirement() -> Requirement {
    let access = device_access();

    if access.complete() {
        return Requirement {
            name:  "Device access",
            found: "/dev/kfd · /dev/dri/render*".to_string(),
            state: State::Met,
            fix:   None
        };
    }

    Requirement {
        name: "Device access",
        found: if access.kfd {
            "/dev/kfd · no render node".to_string()
        } else {
            "no /dev/kfd".to_string()
        },
        state: State::Missing,
        fix: Some(
            "add your user to the render and video groups: sudo usermod -aG render,video $USER — then log out and back in"
                .to_string(),
        ),
    }
}

/// Check the machine against what the engine needs.
///
/// # Arguments
///
/// * `info` — what the machine is made of.
///
/// # Returns
///
/// Every requirement and its state.
#[must_use]
pub fn check(info: &MachineInfo) -> MachineCheck {
    let requirements = vec![
        processor_requirement(info),
        memory_requirement(info),
        graphics_requirement(info),
        accelerator_requirement(info),
        kernel_requirement(info),
        parameters_requirement(info),
        access_requirement(),
        runtime_requirement(info),
    ];

    MachineCheck {
        requirements
    }
}

impl MachineCheck {
    /// Whether every requirement the engine cannot do without is met.
    ///
    /// # Returns
    ///
    /// `true` when the engine can run on this machine.
    #[must_use]
    pub fn ready(&self) -> bool {
        !self
            .requirements
            .iter()
            .any(|requirement| requirement.state == State::Missing)
    }

    /// The requirements that are not met.
    ///
    /// # Returns
    ///
    /// The requirements that failed, in the order they were checked.
    #[must_use]
    pub fn failures(&self) -> Vec<&Requirement> {
        self.requirements
            .iter()
            .filter(|requirement| requirement.state != State::Met)
            .collect()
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
    let result = check(info);

    if result.ready() {
        return Ok(());
    }

    let missing: Vec<&Requirement> = result
        .requirements
        .iter()
        .filter(|requirement| requirement.state == State::Missing)
        .collect();

    crate::cli::output::warn("This machine cannot run Halogen Flash yet:");
    for requirement in &missing {
        crate::cli::output::warn(&format!("  {} — {}", requirement.name, requirement.found));
        if let Some(fix) = &requirement.fix {
            crate::cli::output::info(&format!("    {fix}"));
        }
    }
    crate::cli::output::info("Run `hfs system` for the full report.");

    Err(AppError::Generic {
        message: format!(
            "{} requirement(s) are missing — run `hfs system`",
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
        let result = check(&machine());

        assert!(result.ready());
        assert!(result.failures().is_empty());
    }

    #[test]
    fn a_small_memory_blocks_the_engine() {
        let mut info = machine();
        info.memory.total = 8 * 1024 * 1024 * 1024;

        let result = check(&info);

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

        let result = check(&info);

        assert!(!result.ready());
        assert!(
            result
                .failures()
                .iter()
                .any(|requirement| requirement.name == "Kernel")
        );
    }

    #[test]
    fn every_passthrough_spelling_is_understood() {
        assert!(is_passthrough("iommu.passthrough=1"));
        assert!(is_passthrough("iommu=pt"));
        assert!(is_passthrough("iommu=passthrough"));
        assert!(!is_passthrough("iommu.passthrough=0"));
        assert!(!is_passthrough("amd_iommu=off"));
    }

    #[test]
    fn a_missing_accelerator_is_only_a_warning() {
        let mut info = machine();
        info.npu = None;

        let result = check(&info);

        assert!(result.ready());
        assert!(
            result
                .failures()
                .iter()
                .any(|requirement| requirement.name == "Accelerator")
        );
    }
}
