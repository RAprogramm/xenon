// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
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
    config::Config,
    integrations::claude::settings_point_at_server,
    model_catalog::info,
    registry::{
        local::load,
        npu::{model_size_gib, npu_models}
    },
    server::{last_used_model, last_used_name},
    system::machine::memory,
    weights::gibibytes_f64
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
        check_host_floor(config),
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

/// The host-memory floor the server keeps free when the configuration names
/// none: the upstream default of `HALOGEN_NPU_HOST_FLOOR_GIB`.
const HOST_FLOOR_DEFAULT_GIB: u64 = 4;

/// The host-memory floor the configuration names, in gibibytes.
#[must_use]
pub fn floor_gib(config: &Config) -> f64 {
    let floor = config
        .halogen_npu_host_floor_gib
        .unwrap_or(HOST_FLOOR_DEFAULT_GIB);
    f64::from(u32::try_from(floor).unwrap_or(u32::MAX))
}

/// One model the host-memory floor weighs.
#[derive(Debug, Clone, PartialEq)]
pub struct Resident {
    /// The name the refusal carries.
    pub name: String,
    /// The host memory the model takes once in use, in GiB.
    pub gib:  f64
}

/// The figures of a serve that crosses the host-memory floor.
#[derive(Debug, Clone, PartialEq)]
pub struct Overrun {
    /// The models that cross the line, in load order.
    pub crosses:    Vec<Resident>,
    /// The host memory the models that would load take, in GiB.
    pub needed_gib: f64,
    /// The host memory free when the serve is weighed, in GiB.
    pub free_gib:   f64,
    /// The floor the server keeps free, in GiB.
    pub floor_gib:  f64
}

impl Overrun {
    /// The refusal, one line per figure.
    #[must_use]
    pub fn refusal(&self) -> String {
        let crosses = self
            .crosses
            .iter()
            .map(|item| format!("{} ({:.1} GiB)", item.name, item.gib))
            .collect::<Vec<String>>()
            .join(", ");
        format!(
            "The serve is refused: the models that would load cross the host-memory floor.\n\
             Needed: ~{needed:.1} GiB of host memory.\n\
             Free: {free:.1} GiB of host memory.\n\
             Floor: {floor:.0} GiB the server keeps free — past the floor a request answers 503 host_memory.\n\
             The models that cross: {crosses}.\n\
             Name fewer models: xenon config set HALOGEN_NPU_MODELS <names>.",
            needed = self.needed_gib,
            free = self.free_gib,
            floor = self.floor_gib
        )
    }
}

/// Weigh the models a serve loads against the host memory the floor reserves.
///
/// The models load in order and each takes its share of host memory. The
/// serve crosses the line when the free memory minus the loaded share drops
/// under the floor: the server then answers 503 `host_memory` instead of the
/// host running out of memory. The models from the first crossing on are the
/// ones that cross.
///
/// # Arguments
///
/// * `items` — the models that would load, in load order.
/// * `floor_gib` — the host memory the floor reserves, in GiB.
/// * `free_gib` — the host memory free now, in GiB.
///
/// # Returns
///
/// `None` when the set fits: the free memory keeps the floor after every
/// load. `Some` with the figures when the serve crosses.
#[must_use]
pub fn floor_overrun(items: &[Resident], floor_gib: f64, free_gib: f64) -> Option<Overrun> {
    if items.is_empty() {
        return None;
    }
    let needed_gib: f64 = items.iter().map(|item| item.gib).sum();
    if free_gib - needed_gib >= floor_gib {
        return None;
    }
    let mut taken = 0.0;
    let crosses = items
        .iter()
        .filter_map(|item| {
            taken += item.gib;
            (free_gib - taken < floor_gib).then(|| Resident {
                name: item.name.clone(),
                gib:  item.gib
            })
        })
        .collect();
    Some(Overrun {
        crosses,
        needed_gib,
        free_gib,
        floor_gib
    })
}

/// The models a serve loads: the big model and the NPU set the
/// configuration names.
///
/// The floor weighs the set only when the configuration names NPU models:
/// the NPU engine runs on them. A name the catalog does not know
/// contributes the size its files take on disk.
#[must_use]
pub fn resident_set(config: &Config, main: Option<Resident>) -> Vec<Resident> {
    let Some(named) = npu_models(config) else {
        return Vec::new();
    };
    let mut items = main.into_iter().collect::<Vec<Resident>>();
    for name in named
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let Some(gib) = info(name)
            .map(|entry| entry.gib)
            .or_else(|| model_size_gib(name))
        else {
            continue;
        };
        items.push(Resident {
            name: (*name).to_string(),
            gib
        });
    }
    items
}

/// The big model the machine records as its own, weighed from the catalogs.
///
/// The record names a registry key or an added model: the stock one weighs
/// what its catalog page says, the added one the weights it publishes.
#[must_use]
fn recorded_resident() -> Option<Resident> {
    if let Some(key) = last_used_model() {
        return info(key.as_str()).map(|entry| Resident {
            name: entry.name.to_string(),
            gib:  entry.gib
        });
    }
    let name = last_used_name()?;
    let entry = load()
        .ok()?
        .into_iter()
        .find(|local| local.model.key == name)?;
    Some(Resident {
        name: entry.model.key.clone(),
        gib:  gibibytes_f64(entry.model.total_bytes())
    })
}

/// The host-memory floor: the models that would load must keep it free.
///
/// The big model is the one the machine records as its own — the model the
/// next `xenon model use` without a name loads — resolved through the catalogs.
fn check_host_floor(config: Option<&Config>) -> Check {
    let Some(config) = config else {
        return Check::ok(
            "Host floor",
            "no settings loaded — the floor is not weighed"
        );
    };
    if config.halogen_npu_host_floor_gib == Some(0) {
        return Check::ok(
            "Host floor",
            "the floor is off: HALOGEN_NPU_HOST_FLOOR_GIB is 0"
        );
    }
    if npu_models(config).is_none() {
        return Check::ok(
            "Host floor",
            "no NPU models named — the floor does not apply"
        );
    }
    let free = gibibytes_f64(memory().available);
    if free <= 0.0 {
        return Check::warn("Host floor", "the host memory does not read");
    }
    let floor = floor_gib(config);
    let items = resident_set(config, recorded_resident());
    match floor_overrun(&items, floor, free) {
        None => Check::ok(
            "Host floor",
            format!(
                "~{:.1} GiB of models against {:.1} GiB free — the floor keeps {floor:.0} GiB",
                items.iter().map(|item| item.gib).sum::<f64>(),
                free
            )
        ),
        Some(overrun) => Check::fail(
            "Host floor",
            format!(
                "the models that would load cross the floor — needed ~{needed:.1} GiB, {free:.1} GiB free, floor {floor:.0} GiB: {cross} cross",
                needed = overrun.needed_gib,
                free = overrun.free_gib,
                floor = overrun.floor_gib,
                cross = overrun
                    .crosses
                    .iter()
                    .map(|item| item.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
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

    fn resident(name: &str, gib: f64) -> Resident {
        Resident {
            name: name.to_string(),
            gib
        }
    }

    #[test]
    fn the_over_budget_serve_is_refused_with_names_and_figures() {
        let items = vec![
            resident("main", 10.0),
            resident("first", 10.0),
            resident("second", 10.0),
        ];
        let overrun = floor_overrun(&items, 4.0, 20.0).expect("the set crosses");
        assert_eq!(overrun.needed_gib, 30.0);
        assert_eq!(overrun.free_gib, 20.0);
        assert_eq!(overrun.floor_gib, 4.0);
        let crosses: Vec<&str> = overrun
            .crosses
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(crosses, ["first", "second"]);
        let refusal = overrun.refusal();
        assert!(refusal.contains("first (10.0 GiB)"));
        assert!(refusal.contains("second (10.0 GiB)"));
        assert!(refusal.contains("Needed: ~30.0 GiB"));
        assert!(refusal.contains("Free: 20.0 GiB"));
        assert!(refusal.contains("Floor: 4 GiB"));
        assert!(refusal.contains("503 host_memory"));
        assert!(refusal.contains("xenon config set HALOGEN_NPU_MODELS"));
    }

    /// # Notes
    ///
    /// - The boundary: the free memory keeps exactly the floor after the load.
    #[test]
    fn the_under_budget_serve_proceeds() {
        let items = vec![resident("main", 10.0), resident("small", 10.0)];
        assert!(floor_overrun(&items, 4.0, 100.0).is_none());
        assert!(floor_overrun(&items, 4.0, 24.0).is_none());
        assert!(floor_overrun(&items, 4.0, 23.5).is_some());
    }

    #[test]
    fn an_empty_set_never_crosses() {
        assert!(floor_overrun(&[], 4.0, 0.5).is_none());
    }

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
