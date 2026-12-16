// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! What this machine is made of, and what the engine needs from it.
//!
//! The data comes from the kernel: the processor and the memory from
//! `/proc`, the graphics and the accelerator from `/sys`, the disk from
//! `df`. Every reading may be missing, and a missing reading is reported as
//! unknown rather than guessed.

use std::path::{Path, PathBuf};

/// The processor of the machine.
#[derive(Debug, Clone)]
pub struct CpuInfo {
    /// The marketing name the kernel reports.
    pub model:   String,
    /// The number of logical processors.
    pub threads: usize
}

/// The memory of the machine.
#[derive(Debug, Clone)]
pub struct MemoryInfo {
    /// The installed memory in bytes.
    pub total:     u64,
    /// The memory the kernel can hand out right now, in bytes.
    pub available: u64,
    /// The swap space in bytes.
    pub swap:      u64
}

/// The graphics processor of the machine.
#[derive(Debug, Clone)]
pub struct GpuInfo {
    /// The name of the card.
    pub name:       String,
    /// The video memory in bytes.
    pub vram_total: u64,
    /// The video memory in use, in bytes.
    pub vram_used:  u64,
    /// The graphics translation table in bytes: the memory the engine maps
    /// the model into, which on Strix Halo is the memory of the machine.
    pub gtt_total:  u64,
    /// The driver the card runs on.
    pub driver:     String
}

/// The accelerator of the machine.
#[derive(Debug, Clone)]
pub struct NpuInfo {
    /// The device node of the accelerator.
    pub device: String,
    /// The driver the accelerator runs on.
    pub driver: String
}

/// The disk the weights live on.
#[derive(Debug, Clone)]
pub struct DiskInfo {
    /// The path the reading is about.
    pub path:  String,
    /// The free space in bytes.
    pub free:  u64,
    /// The whole space in bytes.
    pub total: u64
}

/// The kernel of the machine.
#[derive(Debug, Clone)]
pub struct KernelInfo {
    /// The release of the running kernel.
    pub release:    String,
    /// The parameters that decide how the accelerator is reached.
    pub parameters: Vec<String>
}

/// The container runtime of the machine.
#[derive(Debug, Clone)]
pub struct RuntimeInfo {
    /// The name and the version of the runtime.
    pub name: String
}

/// Everything the engine needs from the machine.
#[derive(Debug, Clone)]
pub struct MachineInfo {
    /// The processor.
    pub cpu:     CpuInfo,
    /// The memory.
    pub memory:  MemoryInfo,
    /// The graphics processor, when the machine has one.
    pub gpu:     Option<GpuInfo>,
    /// The accelerator, when the machine has one.
    pub npu:     Option<NpuInfo>,
    /// The disk the weights live on.
    pub disk:    Option<DiskInfo>,
    /// The kernel.
    pub kernel:  KernelInfo,
    /// The container runtime, when the machine has one.
    pub runtime: Option<RuntimeInfo>
}

/// Read the number the kernel reports for a key of `/proc/meminfo`.
///
/// # Arguments
///
/// * `key` — the name of the line, without the colon.
///
/// # Returns
///
/// The value in kibibytes, or `None` when the kernel does not report it.
fn meminfo_kib(key: &str) -> Option<u64> {
    let content = std::fs::read_to_string("/proc/meminfo").ok()?;
    content.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        if name.trim() != key {
            return None;
        }
        value.split_whitespace().next()?.parse::<u64>().ok()
    })
}

/// The memory of the machine.
///
/// # Returns
///
/// The memory the kernel reports.
#[must_use]
pub fn memory() -> MemoryInfo {
    let kib = |key: &str| meminfo_kib(key).unwrap_or(0);
    MemoryInfo {
        total:     kib("MemTotal").saturating_mul(1024),
        available: kib("MemAvailable").saturating_mul(1024),
        swap:      kib("SwapTotal").saturating_mul(1024)
    }
}

/// The processor of the machine.
///
/// # Returns
///
/// The processor the kernel reports.
#[must_use]
pub fn cpu() -> CpuInfo {
    let content = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let model = content
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.trim() == "model name" {
                Some(value.trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "unknown processor".to_string());
    let threads = content
        .lines()
        .filter(|line| line.starts_with("processor"))
        .count();

    CpuInfo {
        model,
        threads: threads.max(1)
    }
}

/// The name of a graphics card, as the PCI database names it.
fn gpu_name(device: &Path) -> String {
    let vendor = read_trimmed(&device.join("vendor")).unwrap_or_default();
    let product = read_trimmed(&device.join("device")).unwrap_or_default();
    if vendor.is_empty() || product.is_empty() {
        return "graphics card".to_string();
    }

    let vendor_id = vendor.trim_start_matches("0x");
    let product_id = product.trim_start_matches("0x");

    if let Some(slot) = pci_slot(device)
        && let Ok(output) = std::process::Command::new("lspci")
            .args(["-s", &slot, "-mm"])
            .output()
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        let fields: Vec<&str> = text
            .split('"')
            .map(str::trim)
            .filter(|field| !field.is_empty())
            .collect();
        let name = fields.get(3).or_else(|| fields.get(2));
        if let Some(name) = name {
            let name = name.split(" [").next().unwrap_or(name).trim();
            if !name.is_empty() {
                return name.to_string();
            }
        }
    }

    format!("PCI {vendor_id}:{product_id}")
}

/// The PCI slot of a device, as `lspci` names it.
fn pci_slot(device: &Path) -> Option<String> {
    let canonical = std::fs::canonicalize(device).ok()?;
    let name = canonical.file_name()?.to_string_lossy().to_string();
    let without_domain = name.split_once(':').map_or(name.as_str(), |(_, rest)| rest);
    let mut parts = without_domain.split(':');
    let device = parts.next()?;
    let function = parts.next()?;
    Some(format!("{device}:{function}"))
}

/// Read a file and trim it.
fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|content| content.trim().to_string())
}

/// The graphics processor of the machine.
///
/// # Returns
///
/// The card folders under `/sys/class/drm`, in name order.
///
/// A connector entry such as `card1-HDMI-A-1` is not a card, so it is left
/// out. The order is the one the machine reports its cards in.
#[must_use]
pub fn card_dirs() -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut cards: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("card") && !name.contains('-'))
        })
        .collect();
    cards.sort();
    cards
}

/// The graphics card, when the machine has one.
#[must_use]
pub fn gpu() -> Option<GpuInfo> {
    for card in card_dirs() {
        let device = card.join("device");
        if !device.exists() {
            continue;
        }

        let vram_total = read_trimmed(&device.join("mem_info_vram_total"))
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        let vram_used = read_trimmed(&device.join("mem_info_vram_used"))
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        let gtt_total = read_trimmed(&device.join("mem_info_gtt_total"))
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        let driver = std::fs::read_link(device.join("driver"))
            .ok()
            .and_then(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().to_string())
            })
            .unwrap_or_else(|| "unknown".to_string());

        return Some(GpuInfo {
            name: gpu_name(&device),
            vram_total,
            vram_used,
            gtt_total,
            driver
        });
    }

    None
}

/// The accelerator of the machine.
///
/// # Returns
///
/// The accelerator, when the machine has one.
pub fn npu() -> Option<NpuInfo> {
    let entries = std::fs::read_dir("/dev/accel").ok()?;
    let mut devices: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("accel"))
        })
        .collect();
    devices.sort();

    let device = devices.into_iter().next()?;
    let driver = std::fs::read_link(format!(
        "/sys/class/accel/{}/device/driver",
        device.file_name()?.to_string_lossy()
    ))
    .ok()
    .and_then(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
    })
    .unwrap_or_else(|| "xdna".to_string());

    Some(NpuInfo {
        device: device.to_string_lossy().to_string(),
        driver
    })
}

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
        || dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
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

    let cmdline = std::fs::read_to_string("/proc/cmdline").unwrap_or_default();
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
        cpu:     cpu(),
        memory:  memory(),
        gpu:     gpu(),
        npu:     npu(),
        disk:    disk(weights_path),
        kernel:  kernel(),
        runtime: runtime()
    }
}
