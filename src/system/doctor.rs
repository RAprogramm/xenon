// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The doctor: the host checks a start depends on, in one pass.
//!
//! The checks come from the upstream documentation and were verified live on
//! the reference machine: the kernel floor for gfx1151 with KFD's shared
//! virtual memory, the GPU firmware, the BIOS memory carve-out, the GTT
//! state, the memlock limit, the IOMMU switch, the NPU device and its
//! fabric-clock unit, and the client settings.

use std::{
    fs::{read_dir, read_to_string},
    path::PathBuf,
    ptr::from_mut
};

use crate::{
    config::Config, integrations::claude::settings_point_at_server, weights::gibibytes_f64
};

/// How a check turned out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// The host is as the start expects it.
    Ok,
    /// The start works, with a caveat worth reading.
    Warn,
    /// The start refuses or degrades until this is fixed.
    Fail
}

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

impl Check {
    fn new(level: Level, name: &str, detail: String) -> Self {
        Self {
            name: name.to_string(),
            level,
            detail
        }
    }

    #[must_use]
    pub fn ok(name: &str, detail: impl Into<String>) -> Self {
        Self::new(Level::Ok, name, detail.into())
    }

    #[must_use]
    pub fn warn(name: &str, detail: impl Into<String>) -> Self {
        Self::new(Level::Warn, name, detail.into())
    }

    #[must_use]
    pub fn fail(name: &str, detail: impl Into<String>) -> Self {
        Self::new(Level::Fail, name, detail.into())
    }
}

/// The KFD node of the Strix Halo GPU, when the topology exposes it.
struct KfdNode {
    capability: u64,
    cwsr_size:  Option<u64>,
    ctl_stack:  Option<u64>,
    simd_count: Option<u64>
}

/// Run every check against the machine.
#[must_use]
pub fn run(config: Option<&Config>) -> Vec<Check> {
    vec![
        check_kernel(),
        check_svm(),
        check_firmware(),
        check_uma(),
        check_gtt(),
        check_memlock(),
        check_iommu(),
        check_npu(config),
        check_fabric_clock(config),
        check_alias(),
    ]
}

/// Whether any check failed.
#[must_use]
pub fn any_failed(checks: &[Check]) -> bool {
    checks.iter().any(|check| check.level == Level::Fail)
}

/// The kernel floor for gfx1151: AMD's fixes landed in 6.18.4.
fn check_kernel() -> Check {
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

/// `6.18.4-cachyos` → `(6, 18, 4)`.
#[must_use]
fn parse_release(release: &str) -> Option<(u32, u32, u32)> {
    let core = release.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// The KFD SVM capability and the CWSR formula, read from the topology.
fn check_svm() -> Check {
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

/// The `gfx_target_version` the Strix Halo GPU reports.
const GFX_TARGET: u64 = 110_501;

/// The topology node whose `gfx_target_version` names Strix Halo.
fn strix_node() -> Option<KfdNode> {
    let root = PathBuf::from("/sys/class/kfd/kfd/topology/nodes");
    for entry in read_dir(root).ok()?.flatten() {
        let properties = read_to_string(entry.path().join("properties")).ok()?;
        let value = |key: &str| {
            properties.lines().find_map(|line| {
                let (name, value) = line.split_once(' ')?;
                (name == key).then(|| value.trim().parse::<u64>().ok())?
            })
        };
        if value("gfx_target_version")? == GFX_TARGET {
            return Some(KfdNode {
                capability: value("capability").unwrap_or(0),
                cwsr_size:  value("cwsr_size"),
                ctl_stack:  value("ctl_stack_size"),
                simd_count: value("simd_count")
            });
        }
    }
    None
}

/// The GPU firmware that fixes the short-prompt dispatch refusal.
fn check_firmware() -> Check {
    const FLOOR: u64 = 0x24;
    for card in read_dir("/sys/class/drm").into_iter().flatten().flatten() {
        let path = card.path().join("device/fw_version/mec_fw_version");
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
                    "MEC {version:#x} predates 0x24: short prompts and images refuse; the engine works around it"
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
fn check_uma() -> Check {
    let mut total = 0_u64;
    for card in read_dir("/sys/class/drm").into_iter().flatten().flatten() {
        let path = card.path().join("device/mem_info_vram_total");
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
fn check_gtt() -> Check {
    for card in read_dir("/sys/class/drm").into_iter().flatten().flatten() {
        let used_path = card.path().join("device/mem_info_gtt_used");
        let total_path = card.path().join("device/mem_info_gtt_total");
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
                        "{used_gib:.1} GiB of GTT is in use — if no model container runs, reboot before starting: the driver kept a dead engine's memory"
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
fn check_memlock() -> Check {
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
            "unlimited — the NPU and the weights lock can pin"
        )
    } else {
        Check::warn(
            "memlock",
            format!(
                "the soft limit is {} bytes; an NPU engine or a weights lock needs unlimited",
                limit.rlim_cur
            )
        )
    }
}

/// The IOMMU switch: off buys prefill speed and takes the NPU away.
fn check_iommu() -> Check {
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
fn check_npu(config: Option<&Config>) -> Check {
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
fn check_fabric_clock(config: Option<&Config>) -> Check {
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

/// The client settings: the alias the tools name, and where it points.
fn check_alias() -> Check {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_release_parses_with_a_suffix() {
        assert_eq!(parse_release("7.3.9-2-cachyos"), Some((7, 3, 9)));
        assert_eq!(parse_release("6.18.4"), Some((6, 18, 4)));
        assert_eq!(parse_release("6.18"), Some((6, 18, 0)));
        assert_eq!(parse_release("cachyos"), None);
    }

    #[test]
    fn the_floor_compares_by_parts() {
        assert!((7, 3, 9) >= (6, 18, 4));
        assert!((6, 18, 3) < (6, 18, 4));
    }

    #[test]
    fn the_cwsr_formula_holds_for_the_reference_machine() {
        let cwsr = 19_185_664_u64;
        let ctl = 16_384_u64;
        let simd = 80_u64;
        assert_eq!(ctl + (simd / 2) * 479_232, cwsr);
    }

    #[test]
    fn the_svm_bit_lives_in_the_reference_capability() {
        let capability = 671_326_848_u64;
        assert!(capability & 0x0800_0000 != 0);
    }
}
