// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The install side: IOMMU boot fixes and the fabric clock unit.

use std::{
    fs::{copy, metadata, read_to_string, set_permissions},
    os::unix::fs::PermissionsExt,
    process::Command
};

use crate::{
    cli::output::have,
    error::{AppError, AppResult},
    system::{
        bootloader::{CmdlineRepair, backup_and_write, grub_rebuild_cmd, repair_kernel_cmdline},
        check::PARAM_IOMMU_OFF
    }
};

const UPSTREAM: &str =
    "https://raw.githubusercontent.com/peonist-ai/halogen-flash-server/main/deploy/host";

/// The command line the IOMMU needs.
const IOMMU_ARGUMENT: &str = crate::system::check::PARAM_IOMMU;

/// The config whose options land on every generated boot entry.
const SDBOOT_MANAGE_CONF: &str = "/etc/sdboot-manage.conf";

/// One line the host install reports.
#[derive(Debug)]
pub enum InstallNote {
    /// A completed step.
    Done(String),
    /// A step that needs the user's hand.
    Warning(String)
}

/// What the host install did, for the CLI to print.
#[derive(Debug)]
pub struct HostInstallReport {
    /// Whether the boot loader was changed.
    pub iommu_changed: bool,
    /// The steps the install took.
    pub notes:         Vec<InstallNote>,
    /// The status lines the fabric clock unit printed.
    pub clock_status:  Vec<String>
}

/// Install host fixes for NPU (requires root).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn host_install() -> AppResult<HostInstallReport> {
    ensure_root()?;
    let (iommu_changed, notes) = install_iommu_fix()?;
    let clock_status = install_fabric_clock_unit()?;
    Ok(HostInstallReport {
        iommu_changed,
        notes,
        clock_status
    })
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
                "Run it as root: sudo xenon model npu host-install (or pkexec xenon model npu host-install)."
                    .to_string()
        });
    }
    Ok(())
}

/// Turn the IOMMU on, wherever the boot loader keeps the kernel arguments.
///
/// # Returns
///
/// `Ok(true, notes)` when the boot loader was changed.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn install_iommu_fix() -> AppResult<(bool, Vec<InstallNote>)> {
    let mut notes = Vec::new();
    if patch_grubby(&mut notes)? {
        return Ok((true, notes));
    }
    let cleaned = patch_sdboot_manage()?;
    if cleaned {
        notes.push(InstallNote::Done(format!(
            "  {PARAM_IOMMU_OFF} removed from LINUX_OPTIONS in {SDBOOT_MANAGE_CONF}"
        )));
    }
    let repaired = repair_kernel_cmdline(&[IOMMU_ARGUMENT.to_string()])?;
    let changed = matches!(
        repaired,
        CmdlineRepair::Grub { .. } | CmdlineRepair::CmdlineFile { .. }
    );
    match repaired {
        CmdlineRepair::Grub {
            rebuilt
        } => {
            notes.push(InstallNote::Done(format!(
                "  {IOMMU_ARGUMENT} added to /etc/default/grub"
            )));
            if rebuilt {
                notes.push(InstallNote::Done("  grub.cfg rebuilt".to_string()));
            } else {
                notes.push(InstallNote::Warning(format!(
                    "  \x1b[33mgrub rebuild failed — run '{}' by hand\x1b[0m",
                    grub_rebuild_cmd()
                )));
            }
        }
        CmdlineRepair::CmdlineFile {
            entries
        } => {
            notes.push(InstallNote::Done(format!(
                "  {PARAM_IOMMU_OFF} replaced with {IOMMU_ARGUMENT} in /etc/kernel/cmdline"
            )));
            for name in entries {
                notes.push(InstallNote::Done(format!("  patched {name}")));
            }
        }
        CmdlineRepair::NoGrubKey | CmdlineRepair::NotFound => {}
    }
    Ok((cleaned || changed, notes))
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
fn patch_grubby(notes: &mut Vec<InstallNote>) -> AppResult<bool> {
    if !have("grubby") {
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
            notes.push(InstallNote::Done(format!(
                "  grubby: added {IOMMU_ARGUMENT} to entry {kernel}"
            )));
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
pub fn patch_sdboot_manage() -> AppResult<bool> {
    if !std::path::Path::new(SDBOOT_MANAGE_CONF).exists() {
        return Ok(false);
    }
    let content = read_to_string(SDBOOT_MANAGE_CONF)?;
    let Some(stripped) = strip_iommu_off(&content) else {
        return Ok(false);
    };
    backup_and_write(std::path::Path::new(SDBOOT_MANAGE_CONF), &stripped)?;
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

/// Install the fabric clock unit and enable it.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn install_fabric_clock_unit() -> AppResult<Vec<String>> {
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
    let script_content = read_to_string(tmp_dir.path().join("halogen-fabric-clock"))?;
    if !script_content.starts_with("#!") {
        return Err(AppError::Generic {
            message: "The fetched clock script is not a script.".to_string()
        });
    }
    copy(
        tmp_dir.path().join("halogen-fabric-clock"),
        "/usr/local/sbin/halogen-fabric-clock"
    )?;
    copy(
        tmp_dir.path().join("halogen-fabric-clock.service"),
        "/etc/systemd/system/halogen-fabric-clock.service"
    )?;
    let mut perms = metadata("/usr/local/sbin/halogen-fabric-clock")?.permissions();
    perms.set_mode(0o755);
    set_permissions("/usr/local/sbin/halogen-fabric-clock", perms)?;
    Command::new("systemctl").args(["daemon-reload"]).status()?;
    Command::new("systemctl")
        .args(["enable", "--now", "halogen-fabric-clock.service"])
        .status()?;
    let output = Command::new("/usr/local/sbin/halogen-fabric-clock")
        .args(["status"])
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| format!("  {line}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{kernels_hiding_iommu, strip_iommu_off};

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
}
