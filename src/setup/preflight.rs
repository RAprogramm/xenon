// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Preflight checks — tools, sudo, GPU access, kernel, kernel params.

use std::process::Command;

use crate::{
    cli::output::{have, ok, warn},
    error::{AppError, AppResult},
    system::check::{PARAM_GTT_SIZE, PARAM_IOMMU, PARAM_IOMMU_OFF, PARAM_TTM, is_passthrough},
};

/// Run all preflight checks.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run_preflight() -> AppResult<()> {
    let colors = crate::cli::output::scheme();
    println!("{}", colors.colorize("bold", "Preflight"));

    check_tools()?;

    check_sudo()?;

    check_gpu_access()?;

    check_kernel_version()?;

    check_kernel_params()?;

    ok("Every preflight check passed.");
    Ok(())
}

fn check_tools() -> AppResult<()> {
    let tools = [
        ("git", "cloning and updates"),
        ("curl", "downloads and API calls"),
        ("podman", "container runtime"),
    ];

    for (tool, purpose) in tools {
        if have(tool) {
            ok(&format!("{tool} — {purpose}"));
        } else {
            return Err(AppError::Generic {
                message: format!(
                    "Missing required tool: {tool} ({purpose}). Install it and run `xenon init` again."
                ),
            });
        }
    }
    Ok(())
}

fn check_sudo() -> AppResult<()> {
    if !have("sudo") {
        return Err(AppError::Generic {
            message: "sudo is not installed. Setup needs it to add packages and configure system settings.\n\
                On Arch, run as root:\n\
                \tpacman -S --needed sudo\n\
                \tusermod -aG wheel $USER\n\
                \tvisudo -f /etc/sudoers.d/wheel  # add: %wheel ALL=(ALL:ALL) ALL\n\
                Then log out, log back in, and run `xenon setup` again.".to_string(),
        });
    }

    let output = Command::new("sudo").args(["-n", "true"]).output()?;

    if !output.status.success() {
        return Err(AppError::Generic {
            message:
                "sudo requires a password. Run `xenon setup` again and enter your password when prompted."
                    .to_string(),
        });
    }

    ok("sudo — available");
    Ok(())
}

fn check_gpu_access() -> AppResult<()> {
    use crate::cli::output::{ok, warn};

    let access = crate::system::check::device_access();

    if access.kfd {
        ok("/dev/kfd — accessible");
    } else {
        warn("/dev/kfd — not accessible");
    }

    if access.render {
        ok("/dev/dri/render* — accessible");
    } else {
        warn("/dev/dri/render* — not accessible");
    }

    if !access.complete() {
        warn(
            "The graphics device is out of reach. Your user is probably not in the 'render' and 'video' groups.",
        );
        warn("Fix it with: sudo usermod -aG render,video $USER");
        warn("Then log out and log back in.");
        return Err(AppError::Generic {
            message: "Graphics access is not set up. Fix the groups and run `xenon setup` again."
                .to_string(),
        });
    }

    Ok(())
}

fn check_kernel_version() -> AppResult<()> {
    use crate::cli::output::{ok, warn};

    let output = Command::new("uname").args(["-r"]).output()?;

    let version_str = String::from_utf8_lossy(&output.stdout).trim().to_string();

    let (major, minor) =
        crate::system::check::kernel_version(&version_str).ok_or_else(|| AppError::Generic {
            message: format!("Could not parse kernel version: {version_str}"),
        })?;

    let minimum = crate::system::check::MINIMUM_KERNEL;
    let minimum_text = format!("{}.{}", minimum.0, minimum.1);
    let enough = major > minimum.0 || (major == minimum.0 && minor >= minimum.1);

    if enough {
        ok(&format!(
            "Kernel {major}.{minor} — the minimum is {minimum_text}"
        ));
    } else {
        warn(&format!(
            "Kernel {major}.{minor} — the minimum is {minimum_text}"
        ));
        warn(&format!(
            "Halogen Flash needs kernel {minimum_text} or newer to register the model files \
             read-only."
        ));
        warn("On Ubuntu, install the HWE kernel: sudo apt install linux-generic-hwe-24.04");
        return Err(AppError::Generic {
            message: format!(
                "The kernel is too old. Upgrade to {minimum_text} or newer and run `xenon setup` \
                 again."
            ),
        });
    }

    Ok(())
}

fn check_kernel_params() -> AppResult<()> {
    use crate::cli::output::{ok, warn};

    let cmdline = std::fs::read_to_string("/proc/cmdline")?;
    let mut issues: Vec<String> = Vec::new();

    if cmdline.contains(PARAM_IOMMU_OFF) {
        issues.push(format!(
            "{PARAM_IOMMU_OFF} hides the NPU from its driver — use {PARAM_IOMMU}"
        ));
    }

    let has_passthrough = cmdline.split_whitespace().any(is_passthrough);

    if !has_passthrough {
        issues.push(format!(
            "IOMMU passthrough is off — add {PARAM_IOMMU} for the best speed and NPU access"
        ));
    }

    if !cmdline.contains("ttm.pages_limit=") {
        issues.push(format!(
            "ttm.pages_limit is not set — add {PARAM_TTM} (120 GiB for a 128 GB machine)"
        ));
    }

    if !cmdline.contains("amdgpu.gttsize=") {
        issues.push(format!(
            "amdgpu.gttsize is not set — add {PARAM_GTT_SIZE} (120 GiB)"
        ));
    }

    if issues.is_empty() {
        ok("Every recommended kernel parameter is in place.");
    } else {
        warn("Some recommended kernel parameters are missing:");
        for issue in &issues {
            warn(&format!("  - {issue}"));
        }
        warn("`xenon setup` can add them; the machine needs a restart after that.");
    }

    Ok(())
}

/// Get the GRUB rebuild command for the current distro.
#[must_use]
pub fn grub_rebuild_cmd() -> String {
    let id = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| {
            for line in s.lines() {
                if line.starts_with("ID=") {
                    return Some(line.trim_start_matches("ID=").trim_matches('"').to_string());
                }
            }
            None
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

/// Write new content over a file, keeping a timestamped copy of the old one.
///
/// # Arguments
///
/// * `path` — the file to replace.
/// * `content` — the content the file gets.
///
/// # Errors
///
/// Returns an error when the copy or the write fails.
fn backup_and_write(path: &str, content: String) -> AppResult<()> {
    let backup = format!(
        "{}.bak.{}",
        path,
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    std::fs::copy(path, &backup)?;
    std::fs::write(path, content)?;

    Ok(())
}

/// Apply kernel parameter fixes (requires root).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn apply_kernel_params() -> AppResult<()> {
    use crate::cli::output::ok;

    ok("The kernel parameters are on their way in.");

    let cmdline_path = "/etc/default/grub";

    if std::path::Path::new(cmdline_path).exists() {
        let mut content = std::fs::read_to_string(cmdline_path)?;

        content = content.replace(PARAM_IOMMU_OFF, "");

        let key = "GRUB_CMDLINE_LINUX_DEFAULT=\"";
        let Some(found) = content.find(key) else {
            return Err(AppError::Generic {
                message: format!(
                    "{cmdline_path} carries no GRUB_CMDLINE_LINUX_DEFAULT line — add \
                     {PARAM_IOMMU}, {PARAM_TTM}, and {PARAM_GTT_SIZE} to the kernel command \
                     line by hand."
                ),
            });
        };
        let insert_pos = found + key.len();

        if !content[insert_pos..].contains(PARAM_IOMMU) {
            content.insert_str(insert_pos, &format!("{PARAM_IOMMU} "));
        }

        if !content.contains("ttm.pages_limit=") {
            content.insert_str(insert_pos, &format!("{PARAM_TTM} {PARAM_GTT_SIZE} "));
        }

        backup_and_write(cmdline_path, content)?;

        let rebuild_cmd = grub_rebuild_cmd();
        let output = Command::new("sh").args(["-c", &rebuild_cmd]).output()?;
        if output.status.success() {
            ok("GRUB configuration updated and rebuilt.");
        } else {
            warn(&format!(
                "GRUB rebuild failed — run '{rebuild_cmd}' manually"
            ));
        }
    } else {
        let cmdline_path = "/etc/kernel/cmdline";
        if std::path::Path::new(cmdline_path).exists() {
            let mut content = std::fs::read_to_string(cmdline_path)?;
            content = content.replace(PARAM_IOMMU_OFF, PARAM_IOMMU);
            if !content.contains(PARAM_IOMMU) {
                content.push(' ');
                content.push_str(PARAM_IOMMU);
            }
            if !content.contains("ttm.pages_limit=") {
                content.push(' ');
                content.push_str(PARAM_TTM);
                content.push(' ');
                content.push_str(PARAM_GTT_SIZE);
            }
            backup_and_write(cmdline_path, content)?;

            let entries_dir = "/boot/loader/entries";
            if std::path::Path::new(entries_dir).exists()
                && let Ok(entries) = std::fs::read_dir(entries_dir)
            {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension() != Some(std::ffi::OsStr::new("conf")) {
                        continue;
                    }
                    if let Ok(mut ec) = std::fs::read_to_string(&path)
                        && ec.contains(PARAM_IOMMU_OFF)
                    {
                        ec = ec.replace(PARAM_IOMMU_OFF, PARAM_IOMMU);
                        let _ = std::fs::write(&path, ec);
                    }
                }
            }
            if crate::npu::host::patch_sdboot_manage()? {
                ok("sdboot-manage options cleaned.");
            }
            ok("systemd-boot cmdline updated.");
        } else {
            warn("No known bootloader config found. Add kernel parameters manually.");
        }
    }

    ok("Kernel parameters applied. Reboot required for changes to take effect.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_grub_rebuild_cmd() {
        let cmd = grub_rebuild_cmd();
        assert_ne!(cmd, "");
    }
}
