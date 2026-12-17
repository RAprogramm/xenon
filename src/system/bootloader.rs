// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The boot loader: the command that rebuilds its configuration, and the
//! kernel command line repair the NPU host install and the setup preflight
//! both run.

use std::{ffi::OsStr, path::Path, process::Command};

use crate::{error::AppResult, system::check::PARAM_IOMMU_OFF};

/// The GRUB defaults file.
const GRUB_DEFAULTS: &str = "/etc/default/grub";

/// The systemd-boot kernel command line file.
const SDBOOT_CMDLINE: &str = "/etc/kernel/cmdline";

/// The folder the systemd-boot loader entries live in.
const LOADER_ENTRIES: &str = "/boot/loader/entries";

/// The GRUB key that carries the kernel command line.
const GRUB_CMDLINE_KEY: &str = "GRUB_CMDLINE_LINUX_DEFAULT=\"";

/// The command that rebuilds the GRUB configuration for this distribution.
#[must_use]
pub fn grub_rebuild_cmd() -> String {
    let id = os_release_id();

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

/// The distribution id from `/etc/os-release`, empty when unreadable.
fn os_release_id() -> String {
    let Ok(content) = std::fs::read_to_string("/etc/os-release") else {
        return String::new();
    };
    os_release_id_from(&content)
}

/// The distribution id inside an os-release document.
fn os_release_id_from(content: &str) -> String {
    content
        .lines()
        .find_map(|line| {
            line.strip_prefix("ID=")
                .map(|value| value.trim_matches('"').to_string())
        })
        .unwrap_or_default()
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
pub fn backup_and_write(path: &Path, content: &str) -> AppResult<()> {
    let backup = format!(
        "{}.bak.{}",
        path.display(),
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    std::fs::copy(path, &backup)?;
    std::fs::write(path, content)?;
    Ok(())
}

/// Which boot loader configuration a kernel command line repair touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CmdlineRepair {
    /// The GRUB defaults were rewritten; the bool says whether the grub
    /// configuration rebuild succeeded.
    Grub {
        /// Whether the grub configuration rebuild succeeded.
        rebuilt: bool
    },
    /// The GRUB defaults carry no `GRUB_CMDLINE_LINUX_DEFAULT` line.
    NoGrubKey,
    /// The systemd-boot command line was rewritten; the names are the loader
    /// entries the repair patched.
    CmdlineFile {
        /// The file names of the loader entries the repair patched.
        entries: Vec<String>
    },
    /// The machine holds no known boot loader configuration.
    NotFound
}

/// Repair the kernel command line wherever the boot loader keeps it.
///
/// The repair drops the argument that hides the NPU, makes sure every given
/// parameter is present, and keeps a timestamped backup of the file before
/// it is rewritten. The GRUB defaults come first and the grub configuration
/// is rebuilt after them; the systemd-boot command line and its loader
/// entries are repaired when the GRUB defaults are absent.
///
/// # Arguments
///
/// * `params` — the kernel parameters the command line carries afterwards; the
///   first one replaces the hiding argument in the systemd-boot files.
///
/// # Errors
///
/// Returns an error when a command line file cannot be read, backed up, or
/// written, or when the grub rebuild command cannot run.
pub fn repair_kernel_cmdline(params: &[String]) -> AppResult<CmdlineRepair> {
    if Path::new(GRUB_DEFAULTS).exists() {
        return repair_grub(params);
    }

    if Path::new(SDBOOT_CMDLINE).exists() {
        let entries = repair_cmdline_file(params)?;
        return Ok(CmdlineRepair::CmdlineFile {
            entries
        });
    }

    Ok(CmdlineRepair::NotFound)
}

/// Rewrite the GRUB defaults with the hiding argument dropped and the missing
/// given parameters inserted, then rebuild the grub configuration.
///
/// # Errors
///
/// Returns an error when the file cannot be read, backed up, or written, or
/// when the rebuild command cannot run.
fn repair_grub(params: &[String]) -> AppResult<CmdlineRepair> {
    let original = std::fs::read_to_string(GRUB_DEFAULTS)?;
    let Some(content) = grub_command_line(&original, params) else {
        return Ok(CmdlineRepair::NoGrubKey);
    };
    backup_and_write(Path::new(GRUB_DEFAULTS), &content)?;

    let rebuild_cmd = grub_rebuild_cmd();
    let succeeded = Command::new("sh")
        .args(["-c", &rebuild_cmd])
        .output()
        .is_ok_and(|output| output.status.success());

    Ok(CmdlineRepair::Grub {
        rebuilt: succeeded
    })
}

/// The GRUB defaults content with the hiding argument dropped and the missing
/// given parameters inserted right after the command line key.
///
/// # Returns
///
/// `None` when the content carries no `GRUB_CMDLINE_LINUX_DEFAULT` line.
fn grub_command_line(content: &str, params: &[String]) -> Option<String> {
    let stripped = content.replace(PARAM_IOMMU_OFF, "");
    let found = stripped.find(GRUB_CMDLINE_KEY)?;

    let insert_pos = found + GRUB_CMDLINE_KEY.len();
    let missing: Vec<&str> = params
        .iter()
        .map(String::as_str)
        .filter(|param| !stripped[insert_pos..].contains(*param))
        .collect();

    if missing.is_empty() {
        return Some(stripped);
    }

    let mut content = stripped;
    content.insert_str(insert_pos, &format!("{} ", missing.join(" ")));
    Some(content)
}

/// Rewrite the systemd-boot command line and its loader entries with the
/// hiding argument replaced and the missing given parameters appended.
///
/// # Errors
///
/// Returns an error when the command line file cannot be read, backed up, or
/// written.
fn repair_cmdline_file(params: &[String]) -> AppResult<Vec<String>> {
    let replacement = params.first().map_or("", String::as_str);
    let original = std::fs::read_to_string(SDBOOT_CMDLINE)?;
    let content = cmdline_content(&original, params);
    backup_and_write(Path::new(SDBOOT_CMDLINE), &content)?;
    Ok(patch_loader_entries(replacement))
}

/// The command line content with the hiding argument replaced by the first
/// given parameter and the still-missing parameters appended.
fn cmdline_content(content: &str, params: &[String]) -> String {
    let replacement = params.first().map_or("", String::as_str);
    let mut content = content.replace(PARAM_IOMMU_OFF, replacement);

    for param in params {
        if !content.contains(param) {
            content.push(' ');
            content.push_str(param);
        }
    }

    content
}

/// Replace the hiding argument in every systemd-boot loader entry.
///
/// # Returns
///
/// The file names of the entries the repair patched.
fn patch_loader_entries(replacement: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(LOADER_ENTRIES) else {
        return Vec::new();
    };

    let mut patched = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension() != Some(OsStr::new("conf")) {
            continue;
        }
        if let Ok(content) = std::fs::read_to_string(&path)
            && content.contains(PARAM_IOMMU_OFF)
        {
            let replaced = content.replace(PARAM_IOMMU_OFF, replacement);
            if std::fs::write(&path, replaced).is_ok()
                && let Some(name) = path.file_name()
            {
                patched.push(name.to_string_lossy().to_string());
            }
        }
    }

    patched
}

#[cfg(test)]
mod tests {
    use super::{cmdline_content, grub_command_line};
    use crate::system::check::{PARAM_GTT_SIZE, PARAM_IOMMU, PARAM_TTM};

    #[test]
    fn the_rebuild_command_is_never_empty() {
        assert_ne!(super::grub_rebuild_cmd(), "");
    }

    #[test]
    fn the_os_release_id_drops_its_quotes() {
        assert_eq!(super::os_release_id_from("ID=arch\n"), "arch");
    }

    #[test]
    fn the_os_release_id_is_empty_without_a_match() {
        assert_eq!(super::os_release_id_from("NAME=x\n"), "");
    }

    #[test]
    fn the_hiding_argument_leaves_the_grub_command_line() {
        let content = "GRUB_CMDLINE_LINUX_DEFAULT=\"quiet amd_iommu=off splash\"\n";
        assert_eq!(
            grub_command_line(content, &[]),
            Some("GRUB_CMDLINE_LINUX_DEFAULT=\"quiet  splash\"\n".to_string())
        );
    }

    #[test]
    fn the_missing_parameters_land_right_after_the_key() {
        let content = "GRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"\n";
        assert_eq!(
            grub_command_line(
                content,
                &[
                    PARAM_IOMMU.to_string(),
                    PARAM_TTM.to_string(),
                    PARAM_GTT_SIZE.to_string()
                ]
            ),
            Some(
                "GRUB_CMDLINE_LINUX_DEFAULT=\"iommu.passthrough=1 ttm.pages_limit=31457280 \
                 amdgpu.gttsize=122880 quiet splash\"\n"
                    .to_string()
            )
        );
    }

    #[test]
    fn a_parameter_already_on_the_line_is_not_inserted_twice() {
        let content = "GRUB_CMDLINE_LINUX_DEFAULT=\"quiet iommu.passthrough=1\"\n";
        assert_eq!(
            grub_command_line(content, &[PARAM_IOMMU.to_string()]),
            Some(content.to_string())
        );
    }

    #[test]
    fn a_grub_file_without_the_command_line_key_answers_nothing() {
        assert_eq!(grub_command_line("GRUB_TIMEOUT=5\n", &[]), None);
    }

    #[test]
    fn the_cmdline_file_trades_the_hiding_argument_for_the_first_parameter() {
        let content = "root=UUID=x ro quiet amd_iommu=off\n";
        assert_eq!(
            cmdline_content(content, &[PARAM_IOMMU.to_string()]),
            "root=UUID=x ro quiet iommu.passthrough=1\n".to_string()
        );
    }

    #[test]
    fn the_cmdline_file_gains_the_parameters_it_lacks() {
        let content = "ro quiet";
        assert_eq!(
            cmdline_content(
                content,
                &[PARAM_IOMMU.to_string(), PARAM_GTT_SIZE.to_string()]
            ),
            "ro quiet iommu.passthrough=1 amdgpu.gttsize=122880".to_string()
        );
    }
}
