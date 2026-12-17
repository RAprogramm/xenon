// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! What each part of the machine must offer: one builder per requirement,
//! each one naming the way to fix it when the machine falls short.

use super::{
    model::{Requirement, State},
    params::{
        MINIMUM_KERNEL, PARAM_GTT_SIZE, PARAM_IOMMU, PARAM_IOMMU_OFF, PARAM_TTM, is_passthrough,
        kernel_version
    }
};
use crate::{registry::gibibytes, system::machine::MachineInfo};

/// The memory the machine needs to run the engine at all.
const MINIMUM_MEMORY_GIB: u64 = 32;

/// The memory the machine needs to run the big model.
const LARGE_MODEL_MEMORY_GIB: u64 = 96;

/// Whether the processor is the one the wrapper is written for.
pub fn processor_requirement(info: &MachineInfo) -> Requirement {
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
pub fn memory_requirement(info: &MachineInfo) -> Requirement {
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
pub fn graphics_requirement(info: &MachineInfo) -> Requirement {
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
pub fn accelerator_requirement(info: &MachineInfo) -> Requirement {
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
pub fn kernel_requirement(info: &MachineInfo) -> Requirement {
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
pub fn parameters_requirement(info: &MachineInfo) -> Requirement {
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
            ))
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
pub fn runtime_requirement(info: &MachineInfo) -> Requirement {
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
