// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU host gates — IOMMU and fabric clock check/install.

use std::{os::unix::fs::PermissionsExt, process::Command};

use crate::{
    config::Config,
    error::{AppError, AppResult},
    npu::load_manifest,
    registry::npu::npu_dir,
    system::check::{PARAM_IOMMU_OFF, is_passthrough}
};

/// The upstream folder that holds the fabric clock files.
const UPSTREAM: &str =
    "https://raw.githubusercontent.com/peonist-ai/halogen-flash-server/main/deploy/host";

/// The command line the IOMMU needs.
const IOMMU_ARGUMENT: &str = crate::system::check::PARAM_IOMMU;

/// The config whose options land on every generated boot entry.
const SDBOOT_MANAGE_CONF: &str = "/etc/sdboot-manage.conf";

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

/// Report the firmware the NPU needs.
fn print_firmware() {
    use crate::cli::output::{field, scheme};
    let colors = scheme();

    let firmware_dir = "/lib/firmware/amdnpu";
    if !std::path::Path::new(firmware_dir).exists() {
        field(
            "Firmware",
            &colors.colorize("red", "missing — install linux-firmware")
        );
        return;
    }

    let count = count_files(firmware_dir);
    field(
        "Firmware",
        &if count == 0 {
            colors.colorize(
                "red",
                &format!("empty — {firmware_dir} holds no firmware, install linux-firmware")
            )
        } else {
            colors.colorize(
                "green",
                &format!("present — {count} files under {firmware_dir}")
            )
        }
    );
}

/// Count the files under a folder, at every depth.
///
/// The NPU firmware sits in per-device subfolders, so a top-level count
/// reads zero even when the driver's firmware is all there.
fn count_files(root: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };

    let mut total = 0;
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            total += count_files(&entry.path().to_string_lossy());
        } else {
            total += 1;
        }
    }
    total
}

/// Read one control of the cards the machine reports.
///
/// # Arguments
///
/// * `name` — the file inside the card's `device` folder, `pp_dpm_fclk` for the
///   fabric clock.
///
/// # Returns
///
/// The contents of the file of the first card that has it, or `None` when no
/// card does.
fn first_card_sysfs_file(name: &str) -> Option<String> {
    crate::system::machine::card_dirs()
        .into_iter()
        .find_map(|card| std::fs::read_to_string(card.join("device").join(name)).ok())
}

/// One level of the fabric clock control, parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FclkLevel {
    /// The index of the level, as the control numbers it.
    level: u32,
    /// The clock the level runs at, in megahertz.
    mhz:   u32,
    /// Whether the control marks this level as the one in use.
    held:  bool
}

/// Parse one line of the `pp_dpm_fclk` control, such as `7: 2000Mhz *`.
#[must_use]
fn parse_fclk_line(line: &str) -> Option<FclkLevel> {
    let (number, rest) = line.split_once(':')?;
    let level: u32 = number.trim().parse().ok()?;
    let held = rest.contains('*');
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let mhz: u32 = digits.parse().ok()?;
    Some(FclkLevel {
        level,
        mhz,
        held
    })
}

/// The highest level the fabric clock control lists, when it answers.
#[must_use]
fn fabric_clock_top() -> Option<FclkLevel> {
    first_card_sysfs_file("pp_dpm_fclk")
        .and_then(|text| text.lines().last().and_then(parse_fclk_line))
}

/// Report the fabric clock the NPU needs.
///
/// `pp_dpm_fclk` lists the levels one per line and marks the level in use with
/// `*`; the NPU needs the last, highest level marked.
fn print_fabric_clock(top: Option<FclkLevel>) {
    let perf = first_card_sysfs_file("power_dpm_force_performance_level")
        .map(|text| text.trim().to_string());

    let colors = crate::cli::output::scheme();
    let fabric_status = top.map_or_else(
        || colors.colorize("red", "no control under /sys/class/drm"),
        |top| {
            if top.held {
                colors.colorize("green", &format!("held at {} MHz", top.mhz))
            } else {
                let perf_text = perf
                    .filter(|perf| !perf.is_empty())
                    .unwrap_or_else(|| "unknown".to_string());
                colors.colorize(
                    "yellow",
                    &format!(
                        "{perf_text}, top level {} MHz not marked — the GPU and the NPU together need it held, or the server refuses to load the NPU model",
                        top.mhz
                    ),
                )
            }
        },
    );
    crate::cli::output::field("Fabric clock", &fabric_status);
}

/// Install host fixes for NPU (requires root).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn host_install() -> AppResult<()> {
    use crate::cli::output::{field, info};

    ensure_root()?;

    println!("NPU — the gates of the machine");
    println!();
    info("  The kernel command line");

    if !install_iommu_fix()? {
        println!(
            "  No systemd-boot, grubby or grub config was found — set {IOMMU_ARGUMENT} by hand before rebooting"
        );
    }

    info("  The fabric clock unit");
    install_fabric_clock_unit()?;

    println!();
    println!("The gates are set. Restart the machine, then run `xenon npu host-check`.");
    field("Next", "`xenon npu probe` measures what the NPU answers");

    Ok(())
}

/// Report that the command needs the root rights.
///
/// # Errors
///
/// Returns an error when the command does not run as root.
fn ensure_root() -> AppResult<()> {
    let output = std::process::Command::new("id").arg("-u").output()?;
    let uid = String::from_utf8_lossy(&output.stdout);
    if uid.trim() != "0" {
        return Err(AppError::PermissionDenied {
            details:
                "Run it as root: sudo xenon npu host-install (or pkexec xenon npu host-install)."
                    .to_string()
        });
    }
    Ok(())
}

/// Turn the IOMMU on, wherever the boot loader keeps the kernel arguments.
///
/// # Returns
///
/// `Ok(true)` when the boot loader was changed.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn install_iommu_fix() -> AppResult<bool> {
    if patch_grubby()? {
        return Ok(true);
    }

    if patch_systemd_boot()? {
        return Ok(true);
    }

    patch_grub()
}

/// Add the IOMMU argument to every kernel entry grubby knows.
///
/// # Returns
///
/// `Ok(true)` when an entry was changed.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn patch_grubby() -> AppResult<bool> {
    if which::which("grubby").is_err() {
        return Ok(false);
    }

    let output = Command::new("grubby").args(["--info=ALL"]).output()?;
    if !output.status.success() {
        return Ok(false);
    }

    let info = String::from_utf8_lossy(&output.stdout);
    let mut fixed = false;

    for kernel in kernels_hiding_iommu(&info) {
        let output = Command::new("grubby")
            .args(["--update-kernel", kernel, "--args", IOMMU_ARGUMENT])
            .output()?;
        if output.status.success() {
            println!("  grubby: added {IOMMU_ARGUMENT} to entry {kernel}");
            fixed = true;
        }
    }

    Ok(fixed)
}

/// The kernel paths whose entry arguments hide the accelerator.
///
/// `grubby --info=ALL` prints one entry per kernel: the `kernel=` line
/// first, the `args=` line after it. The path of the entry is the answer,
/// not the text of the arguments line.
///
/// # Arguments
///
/// * `info` — the output of `grubby --info=ALL`.
///
/// # Returns
///
/// The kernel path of every entry whose arguments carry `amd_iommu=off`.
fn kernels_hiding_iommu(info: &str) -> Vec<&str> {
    let mut kernel: Option<&str> = None;
    let mut found = Vec::new();

    for line in info.lines() {
        if let Some(path) = line.strip_prefix("kernel=") {
            kernel = Some(path.trim().trim_matches('"'));
            continue;
        }
        if line.starts_with("args")
            && line.contains(PARAM_IOMMU_OFF)
            && let Some(path) = kernel
        {
            found.push(path);
        }
    }

    found
}

/// Add the IOMMU argument to the systemd-boot entries.
///
/// # Returns
///
/// `Ok(true)` when an entry was changed.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn patch_systemd_boot() -> AppResult<bool> {
    let fixed = patch_sdboot_manage()?;
    if fixed {
        println!("  {PARAM_IOMMU_OFF} removed from LINUX_OPTIONS in {SDBOOT_MANAGE_CONF}");
    }

    if !std::path::Path::new("/etc/kernel/cmdline").exists() {
        return Ok(fixed);
    }

    patch_cmdline_file("/etc/kernel/cmdline")?;
    println!("  {PARAM_IOMMU_OFF} replaced with {IOMMU_ARGUMENT} in /etc/kernel/cmdline");

    let entries_dir = "/boot/loader/entries";
    if std::path::Path::new(entries_dir).exists()
        && let Ok(entries) = std::fs::read_dir(entries_dir)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension() != Some(std::ffi::OsStr::new("conf")) {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(&path)
                && content.contains(PARAM_IOMMU_OFF)
            {
                let new_content = content.replace(PARAM_IOMMU_OFF, IOMMU_ARGUMENT);
                if std::fs::write(&path, new_content).is_ok() {
                    let name = path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().to_string());
                    println!("  patched {name}");
                }
            }
        }
    }

    Ok(true)
}

/// Remove the hiding argument from the options config.
///
/// `sdboot-manage` appends its `LINUX_OPTIONS` verbatim to every boot entry
/// it generates after a kernel update, so a stale argument in that config
/// rebuilds itself onto the entries and hides the accelerator again.
///
/// # Returns
///
/// `Ok(true)` when the config was rewritten.
///
/// # Errors
///
/// Returns an error when the config cannot be read, copied, or written.
pub(crate) fn patch_sdboot_manage() -> AppResult<bool> {
    if !std::path::Path::new(SDBOOT_MANAGE_CONF).exists() {
        return Ok(false);
    }

    let content = std::fs::read_to_string(SDBOOT_MANAGE_CONF)?;
    let Some(stripped) = strip_iommu_off(&content) else {
        return Ok(false);
    };

    let backup = format!(
        "{}.bak.{}",
        SDBOOT_MANAGE_CONF,
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    std::fs::copy(SDBOOT_MANAGE_CONF, &backup)?;
    std::fs::write(SDBOOT_MANAGE_CONF, stripped)?;

    Ok(true)
}

/// Remove the hiding argument from every options assignment in a config.
///
/// # Arguments
///
/// * `content` — the whole config file.
///
/// # Returns
///
/// The content with the argument removed from every `LINUX_OPTIONS`
/// assignment that carries it, or `None` when no assignment does.
fn strip_iommu_off(content: &str) -> Option<String> {
    let mut changed = false;
    let mut out = String::with_capacity(content.len());

    for line in content.split_inclusive('\n') {
        let (body, eol) = line
            .strip_suffix('\n')
            .map_or((line, ""), |body| (body, "\n"));

        let Some(assigned) = body.strip_prefix("LINUX_OPTIONS=") else {
            out.push_str(line);
            continue;
        };

        let quoted = assigned.starts_with('"');
        let inner = assigned.trim_start_matches('"').trim_end_matches('"');
        let tokens: Vec<&str> = inner.split_whitespace().collect();
        let kept: Vec<&str> = tokens
            .iter()
            .copied()
            .filter(|token| *token != PARAM_IOMMU_OFF)
            .collect();

        if kept.len() == tokens.len() {
            out.push_str(line);
            continue;
        }

        changed = true;
        out.push_str("LINUX_OPTIONS=");
        if quoted {
            out.push('"');
        }
        out.push_str(&kept.join(" "));
        if quoted {
            out.push('"');
        }
        out.push_str(eol);
    }

    changed.then_some(out)
}

/// Add the IOMMU argument to the GRUB configuration.
///
/// # Returns
///
/// `Ok(true)` when the configuration was changed.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn patch_grub() -> AppResult<bool> {
    if !std::path::Path::new("/etc/default/grub").exists() {
        return Ok(false);
    }

    let mut content = std::fs::read_to_string("/etc/default/grub")?;
    let marker = "GRUB_CMDLINE_LINUX_DEFAULT=\"";
    if !content.contains(PARAM_IOMMU_OFF) || !content.contains(marker) {
        return Ok(false);
    }

    std::fs::copy(
        "/etc/default/grub",
        format!(
            "/etc/default/grub.bak.{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        )
    )?;
    content = content.replace(PARAM_IOMMU_OFF, "");

    content = content.replacen(marker, &format!("{marker}{IOMMU_ARGUMENT} "), 1);
    std::fs::write("/etc/default/grub", content)?;
    println!("  {IOMMU_ARGUMENT} added to /etc/default/grub");

    let grub_rebuild = grub_rebuild_cmd();
    let output = Command::new("sh").args(["-c", &grub_rebuild]).output()?;
    if output.status.success() {
        println!("  grub.cfg rebuilt");
    } else {
        eprintln!("  \x1b[33mgrub rebuild failed — run '{grub_rebuild}' by hand\x1b[0m");
    }

    Ok(true)
}

/// Install the fabric clock unit and enable it.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn install_fabric_clock_unit() -> AppResult<()> {
    let tmp_dir = tempfile::tempdir()?;

    for file in ["halogen-fabric-clock", "halogen-fabric-clock.service"] {
        let url = format!("{UPSTREAM}/{file}");
        let dest = tmp_dir.path().join(file);
        let status = Command::new("curl")
            .args(["-fsSL", &url, "-o"])
            .arg(&dest)
            .status()?;
        if !status.success() {
            return Err(AppError::Generic {
                message: format!("Could not fetch {file} from upstream")
            });
        }
    }

    let script_content = std::fs::read_to_string(tmp_dir.path().join("halogen-fabric-clock"))?;
    if !script_content.starts_with("#!") {
        return Err(AppError::Generic {
            message: "The fetched clock script is not a script.".to_string()
        });
    }

    std::fs::copy(
        tmp_dir.path().join("halogen-fabric-clock"),
        "/usr/local/sbin/halogen-fabric-clock"
    )?;
    std::fs::copy(
        tmp_dir.path().join("halogen-fabric-clock.service"),
        "/etc/systemd/system/halogen-fabric-clock.service"
    )?;

    let mut perms = std::fs::metadata("/usr/local/sbin/halogen-fabric-clock")?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions("/usr/local/sbin/halogen-fabric-clock", perms)?;

    Command::new("systemctl").args(["daemon-reload"]).status()?;
    Command::new("systemctl")
        .args(["enable", "--now", "halogen-fabric-clock.service"])
        .status()?;

    let output = Command::new("/usr/local/sbin/halogen-fabric-clock")
        .args(["status"])
        .output()?;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        println!("  {line}");
    }

    Ok(())
}

/// Replace the IOMMU argument in a kernel command line file.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn patch_cmdline_file(path: &str) -> AppResult<()> {
    let mut content = std::fs::read_to_string(path)?;
    let backup = format!(
        "{}.bak.{}",
        path,
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    std::fs::copy(path, &backup)?;

    content = content.replace(
        &format!(" {PARAM_IOMMU_OFF} "),
        &format!(" {IOMMU_ARGUMENT} ")
    );
    content = content.replace(PARAM_IOMMU_OFF, IOMMU_ARGUMENT);

    if !content.contains(IOMMU_ARGUMENT) {
        let argument = format!(" {IOMMU_ARGUMENT}");
        content.push_str(&argument);
    }

    std::fs::write(path, content)?;
    Ok(())
}

/// The command that rebuilds the boot configuration.
///
/// # Returns
///
/// The command line that rebuilds the boot configuration.
fn grub_rebuild_cmd() -> String {
    let id = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|content| {
            content.lines().find_map(|line| {
                line.strip_prefix("ID=")
                    .map(|value| value.trim_matches('"').to_string())
            })
        })
        .unwrap_or_default();

    match id.as_str() {
        "ubuntu" | "debian" => {
            if which::which("update-grub").is_ok() {
                "update-grub".to_string()
            } else {
                "grub-mkconfig -o /boot/grub/grub.cfg".to_string()
            }
        }
        "fedora" | "rhel" | "centos" | "rocky" | "almalinux" => {
            "grub2-mkconfig -o /boot/grub2/grub.cfg".to_string()
        }
        "arch" => "grub-mkconfig -o /boot/grub/grub.cfg".to_string(),
        _ => {
            if which::which("update-grub").is_ok() {
                "update-grub".to_string()
            } else if which::which("grub2-mkconfig").is_ok() {
                "grub2-mkconfig -o /boot/grub2/grub.cfg".to_string()
            } else {
                "grub-mkconfig -o /boot/grub/grub.cfg".to_string()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FclkLevel, kernels_hiding_iommu, parse_fclk_line, strip_iommu_off};

    const INFO: &str = "\
index=0
kernel=/boot/vmlinuz-6.14.0-1-default
root=UUID=2f0a9c31-1f2f-4d3e-9b1a-6c2d5e8f7a10 ro quiet splash
args=\"root=UUID=2f0a9c31-1f2f-4d3e-9b1a-6c2d5e8f7a10 ro quiet splash\"

index=1
kernel=/boot/vmlinuz-6.15.0-1-default
root=UUID=2f0a9c31-1f2f-4d3e-9b1a-6c2d5e8f7a10 ro quiet amd_iommu=off
args=\"root=UUID=2f0a9c31-1f2f-4d3e-9b1a-6c2d5e8f7a10 ro quiet amd_iommu=off\"
";

    #[test]
    fn the_kernel_path_of_the_hiding_entry_is_named() {
        assert_eq!(
            kernels_hiding_iommu(INFO),
            vec!["/boot/vmlinuz-6.15.0-1-default"]
        );
    }

    #[test]
    fn an_entry_without_the_argument_is_left_alone() {
        let info = "index=0\nkernel=/boot/vmlinuz\nargs=\"ro quiet\"\n";
        assert_eq!(kernels_hiding_iommu(info), Vec::<&str>::new());
    }

    #[test]
    fn arguments_before_any_kernel_line_are_ignored() {
        let info = "args=\"amd_iommu=off\"\n";
        assert_eq!(kernels_hiding_iommu(info), Vec::<&str>::new());
    }

    #[test]
    fn the_hiding_argument_leaves_the_options_line() {
        let content = "# options\nLINUX_OPTIONS=\"quiet amd_iommu=off splash\"\n";
        assert_eq!(
            strip_iommu_off(content),
            Some("# options\nLINUX_OPTIONS=\"quiet splash\"\n".to_string())
        );
    }

    #[test]
    fn an_unquoted_options_line_loses_the_argument() {
        assert_eq!(
            strip_iommu_off("LINUX_OPTIONS=quiet amd_iommu=off\n"),
            Some("LINUX_OPTIONS=quiet\n".to_string())
        );
    }

    #[test]
    fn an_options_line_without_the_argument_is_untouched() {
        let content = "LINUX_OPTIONS=\"quiet splash\"\nOTHER=1\n";
        assert_eq!(strip_iommu_off(content), None);
    }

    #[test]
    fn a_commented_options_line_is_untouched() {
        let content = "#LINUX_OPTIONS=\"amd_iommu=off\"\n";
        assert_eq!(strip_iommu_off(content), None);
    }

    #[test]
    fn a_marked_fclk_line_reads_as_held() {
        assert_eq!(
            parse_fclk_line("7: 2000Mhz *"),
            Some(FclkLevel {
                level: 7,
                mhz:   2000,
                held:  true
            })
        );
    }

    #[test]
    fn an_unmarked_fclk_line_reads_as_not_held() {
        assert_eq!(
            parse_fclk_line("6: 1850Mhz "),
            Some(FclkLevel {
                level: 6,
                mhz:   1850,
                held:  false
            })
        );
    }

    #[test]
    fn a_line_without_a_level_reads_as_nothing() {
        assert_eq!(parse_fclk_line("2000Mhz"), None);
    }
}
