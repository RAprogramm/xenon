// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Reading the disk, the kernel, and the container runtime, and the full
//! detection built from every probe.

use std::{fs::read_to_string, path::Path};

use super::{
    cards, cpu,
    info::{DiskInfo, KernelInfo, MachineInfo, RuntimeInfo},
    memory
};

/// The disk the weights live on.
///
/// # Arguments
///
/// * `path` — the folder the weights live in, when the configuration names one.
///   The home folder is the fallback, so the report always names a disk.
///
/// # Returns
///
/// The free space of the disk, when it can be read.
#[must_use]
pub fn disk(path: Option<&Path>) -> Option<DiskInfo> {
    let target = path.map_or_else(
        || dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/")),
        Path::to_path_buf
    );
    let output = std::process::Command::new("df")
        .args([
            "-B1",
            "--output=size,avail,target",
            &target.to_string_lossy()
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().nth(1)?;
    let mut fields = line.split_whitespace();
    let total = fields.next()?.parse::<u64>().ok()?;
    let free = fields.next()?.parse::<u64>().ok()?;
    Some(DiskInfo {
        path: target.to_string_lossy().to_string(),
        free,
        total
    })
}

/// The kernel of the machine.
///
/// # Returns
///
/// The kernel the machine runs on.
#[must_use]
pub fn kernel() -> KernelInfo {
    let release = std::process::Command::new("uname")
        .args(["-r"])
        .output()
        .ok()
        .map_or_else(
            || "unknown".to_string(),
            |output| String::from_utf8_lossy(&output.stdout).trim().to_string()
        );
    let cmdline = read_to_string("/proc/cmdline").unwrap_or_default();
    let mut parameters = Vec::new();
    for wanted in crate::system::check::KERNEL_PARAMETERS {
        if let Some(value) = cmdline
            .split_whitespace()
            .find(|item| item.starts_with(wanted))
        {
            parameters.push(value.to_string());
        }
    }
    KernelInfo {
        release,
        parameters
    }
}

/// The container runtime of the machine.
///
/// # Returns
///
/// The runtime, when the machine has one.
#[must_use]
pub fn runtime() -> Option<RuntimeInfo> {
    let output = std::process::Command::new("podman")
        .arg("--version")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if name.is_empty() {
        return None;
    }
    Some(RuntimeInfo {
        name
    })
}

/// Read everything the engine needs from the machine.
///
/// # Arguments
///
/// * `weights_path` — the folder the weights live in, when the configuration
///   names one.
///
/// # Returns
///
/// What this machine is made of.
#[must_use]
pub fn detect(weights_path: Option<&Path>) -> MachineInfo {
    MachineInfo {
        cpu:     cpu::cpu(),
        memory:  memory::memory(),
        gpu:     cards::gpu(),
        npu:     cards::npu(),
        disk:    disk(weights_path),
        kernel:  kernel(),
        runtime: runtime()
    }
}
