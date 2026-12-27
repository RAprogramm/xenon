// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The checks the doctor runs: the kernel floor, the firmware, the memory
//! carve-out, the GTT state, the limits, the NPU, the context, the weights and
//! the client settings.

use std::{fs::read_to_string, path::PathBuf, ptr::from_mut};

use super::{
    context::check_context,
    host::{check_host_floor, parse_release},
    loom::{check_loom_cache, check_loom_refusals, check_loom_slots},
    report::{Level, strix_node},
    weights::check_weights
};
use crate::{
    config::Config, integrations::claude::settings_point_at_server, weights::gibibytes_f64
};
/// One check the doctor reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// The short name of the check.
    pub name:   String,
    /// How it turned out.
    pub level:  Level,
    /// The sentence that says what was found.
    pub detail: String
}

/// Run every check against the machine.
#[must_use]
pub fn run(config: Option<&Config>) -> Vec<Check> {
    let checks = vec![
        check_kernel(),
        check_svm(),
        check_firmware(),
        check_uma(),
        check_gtt(),
        check_memlock(),
        check_iommu(),
        check_npu(config),
        check_fabric_clock(config),
        check_host_floor(config),
        check_context(config),
        check_loom_slots(config),
        check_loom_refusals(config),
        check_loom_cache(config),
        check_weights(config),
        check_records(config),
        check_alias(),
    ];
    for check in &checks {
        tracing::debug!(check = %check.name, level = ?check.level, "a doctor check ends");
    }
    checks
}

/// Whether any check failed.
#[must_use]
pub fn any_failed(checks: &[Check]) -> bool {
    checks.iter().any(|check| check.level == Level::Fail)
}

/// The kernel floor for gfx1151: AMD's fixes landed in 6.18.4.
pub fn check_kernel() -> Check {
    let release = read_to_string("/proc/sys/kernel/osrelease")
        .map_or_else(|_| String::from("unknown"), |text| text.trim().to_string());
    let floor = (6, 18, 4);
    match parse_release(&release) {
        Some(version) if version >= floor => Check::ok(
            "Kernel",
            format!("{release} — the gfx1151 fixes are in (floor 6.18.4)")
        ),
        Some(_) => Check::fail(
            "Kernel",
            format!(
                "{release} is below the 6.18.4 floor for gfx1151; the start refuses or stalls"
            )
        ),
        None => Check::warn("Kernel", format!("{release} — the version does not parse"))
    }
}

/// The KFD SVM capability and the CWSR formula, read from the topology.
pub fn check_svm() -> Check {
    const SVM_BIT: u64 = 0x0800_0000;
    let Some(node) = strix_node() else {
        return Check::warn(
            "KFD SVM",
            "the Strix Halo node (gfx_target 110501) is not in the topology"
        );
    };
    let svm = node.capability & SVM_BIT != 0;
    let fixes = node
        .cwsr_size
        .zip(node.ctl_stack)
        .zip(node.simd_count)
        .map(|((cwsr, ctl), simd)| cwsr == ctl + (simd / 2) * 479_232);
    match (svm, fixes) {
        (true, Some(true)) => Check::ok(
            "KFD SVM",
            format!(
                "capability {:#x} carries the SVM bit; the cwsr formula holds",
                node.capability
            )
        ),
        (true, _) => Check::warn(
            "KFD SVM",
            "the SVM bit is set but the CWSR formula does not hold — the kernel may lack the gfx1151 fixes"
        ),
        (false, _) => Check::fail(
            "KFD SVM",
            "the kernel is built without CONFIG_HSA_AMD_SVM: every read-only registration fails"
        )
    }
}

/// The GPU firmware that fixes the short-prompt dispatch refusal.
pub fn check_firmware() -> Check {
    const FLOOR: u64 = 0x24;
    for card in xenon_models::telemetry::card_dirs() {
        let path = card.join("device/fw_version/mec_fw_version");
        let Some(text) = read_to_string(&path).ok().map(|t| t.trim().to_string()) else {
            continue;
        };
        let parsed = u64::from_str_radix(text.trim_start_matches("0x"), 16)
            .or_else(|_| text.parse::<u64>());
        return match parsed {
            Ok(version) if version >= FLOOR => Check::ok(
                "GPU firmware",
                format!("MEC {version:#x} — the dispatch fix is in")
            ),
            Ok(version) => Check::warn(
                "GPU firmware",
                format!(
                    "MEC {version:#x} predates 0x24: short prompts and images refuse; Halogen Flash works around it"
                )
            ),
            Err(_) => Check::warn("GPU firmware", format!("the value {text:?} does not parse"))
        };
    }
    Check::warn(
        "GPU firmware",
        "no mec_fw_version exposed — the check does not apply"
    )
}

/// The BIOS carve-out: a large Auto value silently shrinks the machine.
pub fn check_uma() -> Check {
    let mut total = 0_u64;
    for card in xenon_models::telemetry::card_dirs() {
        let path = card.join("device/mem_info_vram_total");
        if let Ok(text) = read_to_string(&path) {
            total = total.max(text.trim().parse().unwrap_or(0));
        }
    }
    let gib = gibibytes_f64(total);
    if gib == 0.0 {
        Check::warn(
            "UMA carve-out",
            "no vram total exposed — check the BIOS setting by hand"
        )
    } else if gib > 8.0 {
        Check::fail(
            "UMA carve-out",
            format!(
                "{gib:.0} GiB is carved out in firmware: set the frame buffer to its explicit minimum"
            )
        )
    } else {
        Check::ok(
            "UMA carve-out",
            format!("{gib:.0} GiB — the minimum, as the docs advise")
        )
    }
}

/// The GTT state: a leak strands the host until reboot.
pub fn check_gtt() -> Check {
    for card in xenon_models::telemetry::card_dirs() {
        let used_path = card.join("device/mem_info_gtt_used");
        let total_path = card.join("device/mem_info_gtt_total");
        if let (Ok(used), Ok(total)) = (read_to_string(&used_path), read_to_string(&total_path)) {
            let used = used.trim().parse::<u64>().unwrap_or(0);
            let total = total.trim().parse::<u64>().unwrap_or(0);
            if total == 0 {
                continue;
            }
            let used_gib = gibibytes_f64(used);
            return if used_gib > 40.0 {
                Check::fail(
                    "GTT",
                    format!(
                        "{used_gib:.1} GiB of GTT is in use — if no model runs, reboot before starting: the driver kept the memory of a server that died"
                    )
                )
            } else {
                Check::ok("GTT", format!("{used_gib:.1} GiB in use"))
            };
        }
    }
    Check::warn("GTT", "no gtt counters exposed")
}

/// The memlock limit the rootless container runs under.
///
/// # Notes
///
/// - SAFETY: `getrlimit` only writes through the mutable reference, which
///   outlives the call, and `RLIMIT_MEMLOCK` is a constant resource id.
pub fn check_memlock() -> Check {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0
    };
    let result = unsafe { libc::getrlimit(libc::RLIMIT_MEMLOCK, from_mut(&mut limit)) };
    if result != 0 {
        return Check::warn("memlock", "the limit does not read");
    }
    if limit.rlim_cur == libc::RLIM_INFINITY {
        Check::ok(
            "memlock",
            "unlimited — the NPU models and the model files lock can pin memory"
        )
    } else {
        Check::warn(
            "memlock",
            format!(
                "the soft limit is {} bytes; the NPU models and the model files lock need unlimited",
                limit.rlim_cur
            )
        )
    }
}

/// The IOMMU switch: off buys prefill speed and takes the NPU away.
pub fn check_iommu() -> Check {
    let cmdline = read_to_string("/proc/cmdline").unwrap_or_default();
    if cmdline.contains("amd_iommu=off") {
        Check::fail(
            "IOMMU",
            "amd_iommu=off: the NPU is dead by the kernel command line (the prefill gain is 13-16%)"
        )
    } else {
        Check::ok("IOMMU", "on — the NPU works (iommu=pt would keep it too)")
    }
}

/// The NPU device, when the configuration names NPU models.
pub fn check_npu(config: Option<&Config>) -> Check {
    let wanted = config
        .and_then(|config| config.halogen_npu_models.as_deref())
        .is_some_and(|models| !models.trim().is_empty());
    let device = PathBuf::from("/dev/accel/accel0");
    if !device.exists() {
        return if wanted {
            Check::fail(
                "NPU",
                "no /dev/accel/accel0, but HALOGEN_NPU_MODELS is set — the start refuses"
            )
        } else {
            Check::ok("NPU", "no device and none wanted")
        };
    }
    if wanted {
        Check::ok("NPU", "/dev/accel/accel0 present and the models are named")
    } else {
        Check::ok("NPU", "/dev/accel/accel0 present; no models named")
    }
}

/// The fabric-clock unit the rootless NPU start requires.
pub fn check_fabric_clock(config: Option<&Config>) -> Check {
    let wanted = config
        .and_then(|config| config.halogen_npu_models.as_deref())
        .is_some_and(|models| !models.trim().is_empty());
    if !wanted {
        return Check::ok(
            "Fabric clock",
            "no NPU models named — the unit is not needed"
        );
    }
    let output = std::process::Command::new("/usr/local/sbin/halogen-fabric-clock")
        .args(["status"])
        .output();
    match output {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if stdout.contains("held") {
                Check::ok(
                    "Fabric clock",
                    "the GPU fabric clock is held at its top speed"
                )
            } else {
                Check::warn(
                    "Fabric clock",
                    "the unit is installed but the clock is not held"
                )
            }
        }
        _ => Check::warn(
            "Fabric clock",
            "the halogen-fabric-clock unit is not installed or not working — install with `xenon model npu host-install`"
        )
    }
}

/// The request records: text on disk is a privacy decision, not a default.
///
/// The engine records every request once `HALOGEN_RECORD_DIR` is set, and
/// `HALOGEN_RECORD_TEXT` defaults to `all` — the text of every prompt and
/// reply lands in the folder. The check refuses to call that OK when nobody
/// chose it.
pub fn check_records(config: Option<&Config>) -> Check {
    let Some(config) = config else {
        return Check::ok(
            "Records",
            "no settings loaded — the records are not checked"
        );
    };
    let Some(dir) = config
        .halogen_record_dir
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
    else {
        return Check::ok("Records", "off — no request is written to disk");
    };
    match config.halogen_record_text.as_deref().map(str::trim) {
        Some("none") => Check::ok(
            "Records",
            format!("{dir} — the numbers only, no text of the prompts")
        ),
        None => Check::warn(
            "Records",
            format!(
                "{dir} records every request with its text: `HALOGEN_RECORD_TEXT` defaults to all. Set it to none to keep only the numbers, or name the fields to keep"
            )
        ),
        Some(text) => Check::warn(
            "Records",
            format!(
                "{dir} keeps the request text the {text:?} list names — check that the fields fit the machine's trust"
            )
        )
    }
}

/// The client settings: the alias the tools name, and where it points.
pub fn check_alias() -> Check {
    if settings_point_at_server() {
        Check::ok(
            "Client alias",
            "Claude Code names the server alias and the base URL points here"
        )
    } else {
        Check::warn(
            "Client alias",
            "the Claude Code settings do not point at this server — run `xenon integrations claude`"
        )
    }
}
