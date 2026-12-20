// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Reading the graphics card and the accelerator from `/sys` and `/dev`.

use std::{
    fs::{canonicalize, read_dir, read_link, read_to_string},
    path::{Path, PathBuf}
};

use super::info::{GpuInfo, NpuInfo};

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
            let name = name.trim();
            if !name.is_empty() {
                return name.to_string();
            }
        }
    }
    format!("PCI {vendor_id}:{product_id}")
}

/// The PCI slot of a device, as `lspci` names it.
fn pci_slot(device: &Path) -> Option<String> {
    let canonical = canonicalize(device).ok()?;
    let name = canonical.file_name()?.to_string_lossy().to_string();
    let without_domain = name.split_once(':').map_or(name.as_str(), |(_, rest)| rest);
    let mut parts = without_domain.split(':');
    let device = parts.next()?;
    let function = parts.next()?;
    Some(format!("{device}:{function}"))
}

/// Read a file and trim it.
fn read_trimmed(path: &Path) -> Option<String> {
    read_to_string(path)
        .ok()
        .map(|content| content.trim().to_string())
}

/// The number a card folder carries in its name, when it carries one.
fn card_number(path: &Path) -> Option<u32> {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("card"))
        .and_then(|number| number.parse().ok())
}

/// The graphics processor of the machine.
///
/// # Returns
///
/// The card folders under `/sys/class/drm`, in card number order.
///
/// A connector entry such as `card1-HDMI-A-1` is not a card, so it is left
/// out. Names without a number keep the lexicographic order after the ones
/// with it.
#[must_use]
pub fn card_dirs() -> Vec<PathBuf> {
    let Ok(entries) = read_dir("/sys/class/drm") else {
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
    cards.sort_by(|a, b| card_number(a).cmp(&card_number(b)).then_with(|| a.cmp(b)));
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
        let driver = read_link(device.join("driver"))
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
    let entries = read_dir("/dev/accel").ok()?;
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
    let driver = read_link(format!(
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
