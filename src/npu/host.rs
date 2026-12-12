// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU host gates — IOMMU and fabric clock check/install.

use std::{os::unix::fs::PermissionsExt, process::Command};

use crate::{
    config::Config,
    error::{AppError, AppResult},
    npu::load_manifest,
    registry::npu::{npu_device_for_container, npu_dir},
    system::check::{PARAM_IOMMU_OFF, is_passthrough}
};

/// The upstream folder that holds the fabric clock files.
const UPSTREAM: &str =
    "https://raw.githubusercontent.com/peonist-ai/halogen-flash-server/main/deploy/host";

/// The command line the IOMMU needs.
const IOMMU_ARGUMENT: &str = crate::system::check::PARAM_IOMMU;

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

    field("IOMMU", &iommu_status()?);

    match npu_device_for_container(config) {
        Some(device) => field("Device", &colors.colorize("green", &device)),
        None => field(
            "Device",
            &colors.colorize("red", "/dev/accel/accel0 is missing")
        )
    }

    print_firmware();
    print_fabric_clock();

    println!();

    let model_ids = crate::npu::configured_npu_ids(config);
    if model_ids.is_empty() {
        println!("HALOGEN_NPU_MODELS names no NPU model yet.");
    } else {
        let manifest = load_manifest(config).await.ok();
        let total_gib = manifest
            .as_ref()
            .map_or(0, |manifest| manifest.total_pinned_gib(&model_ids, &npu_dir()));
        println!(
            "HALOGEN_NPU_MODELS names: {} ({total_gib} GiB of host memory, on top of the big model)",
            model_ids.join(", ")
        );
    }

    println!();
    println!("To clear both gates: sudo hfs npu host-install");
    println!("Without sudo: pkexec hfs npu host-install");

    Ok(())
}

/// The state the IOMMU is in.
///
/// # Errors
///
/// Returns an error when the kernel command line cannot be read.
fn iommu_status() -> AppResult<String> {
    let colors = crate::cli::output::scheme();
    let cmdline = std::fs::read_to_string("/proc/cmdline")?;

    if cmdline.contains(PARAM_IOMMU_OFF) {
        Ok(colors.colorize(
            "red",
            &format!("off — {PARAM_IOMMU_OFF} is on the kernel command line, the driver cannot bind the NPU")
        ))
    } else if cmdline.split_whitespace().any(is_passthrough) {
        Ok(colors.colorize(
            "green",
            "passthrough — the NPU runs and the GPU pays no address translation"
        ))
    } else if std::path::Path::new("/sys/kernel/iommu_groups").exists()
        && std::fs::read_dir("/sys/kernel/iommu_groups")?
            .next()
            .is_some()
    {
        Ok(colors.colorize(
            "green",
            "on (translated) — the NPU runs, the GPU pays for it"
        ))
    } else {
        Ok(colors.colorize("red", "off and no groups — the NPU cannot run"))
    }
}

/// Report the firmware the NPU needs.
fn print_firmware() {
    use crate::cli::output::{field, scheme};
    let colors = scheme();

    let firmware_dir = "/lib/firmware/amdnpu";
    if std::path::Path::new(firmware_dir).exists() {
        let files: Vec<_> = std::fs::read_dir(firmware_dir).map_or_else(
            |_| Vec::new(),
            |entries| {
                entries
                    .filter_map(std::result::Result::ok)
                    .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
                    .map(|entry| entry.file_name().to_string_lossy().to_string())
                    .collect()
            }
        );
        let count = files.len();
        field(
            "Firmware",
            &colors.colorize(
                "green",
                &format!("present — {count} files in {firmware_dir}")
            )
        );
    } else {
        field(
            "Firmware",
            &colors.colorize("red", "missing — install linux-firmware")
        );
    }
}

/// Report the fabric clock the NPU needs.
fn print_fabric_clock() {
    let fclk = std::fs::read_dir("/sys/class/drm")
        .ok()
        .and_then(|entries| {
            entries
                .filter_map(std::result::Result::ok)
                .find(|entry| entry.file_name().to_string_lossy().starts_with("card"))
        })
        .and_then(|entry| std::fs::read_to_string(entry.path().join("device/pp_dpm_fclk")).ok())
        .and_then(|text| text.lines().last().map(String::from));

    let perf = std::fs::read_dir("/sys/class/drm")
        .ok()
        .and_then(|entries| {
            entries
                .filter_map(std::result::Result::ok)
                .find(|entry| entry.file_name().to_string_lossy().starts_with("card"))
        })
        .and_then(|entry| {
            std::fs::read_to_string(
                entry
                    .path()
                    .join("device/power_dpm_force_performance_level")
            )
            .ok()
        })
        .map(|text| text.trim().to_string());

    let colors = crate::cli::output::scheme();
    let fabric_status = fclk.map_or_else(
        || colors.colorize("red", "no control under /sys/class/drm"),
        |fclk| {
            if fclk.starts_with('*') {
                colors.colorize("green", &format!("held at {fclk}"))
            } else {
                colors.colorize(
                    "yellow",
                    &format!(
                        "{}, top level {} — the GPU and the NPU together need it held, or the server refuses to load the NPU model",
                        perf.unwrap_or_default(),
                        fclk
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
    println!("The gates are set. Restart the machine, then run `hfs npu host-check`.");
    field("Next", "`hfs npu probe` measures what the NPU answers");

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
            details: "Run it as root: sudo hfs npu host-install (or pkexec hfs npu host-install)."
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
    if !std::path::Path::new("/etc/kernel/cmdline").exists() {
        return Ok(false);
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

    content = content.replace(&format!(" {PARAM_IOMMU_OFF} "), &format!(" {IOMMU_ARGUMENT} "));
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
    use super::kernels_hiding_iommu;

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
}
