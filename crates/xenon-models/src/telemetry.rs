// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The hardware telemetry of the machine, read from the kernel's sysfs.
//!
//! The amdgpu driver exposes the graphics card through `hwmon` (the
//! temperature and the power) and the device directory (the VRAM and the
//! busy share). One read of a handful of small files answers what a
//! hardware widget shows: the degrees, the watts, the load and the memory.

use std::{
    fs::{read_dir, read_to_string},
    path::{Path, PathBuf}
};

use num_traits::ToPrimitive;

/// The telemetry of one graphics card.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GpuTelemetry {
    /// The edge temperature, in degrees Celsius.
    pub temperature_c: Option<f64>,
    /// The junction temperature, in degrees Celsius.
    pub junction_c:    Option<f64>,
    /// The package power, in watts.
    pub power_w:       Option<f64>,
    /// The busy share of the GPU, 0..=1.
    pub busy:          Option<f64>,
    /// The VRAM in use, in bytes.
    pub vram_used:     Option<u64>,
    /// The VRAM installed, in bytes.
    pub vram_total:    Option<u64>,
    /// The GTT (unified memory) in use, in bytes — on Strix Halo the model
    /// lives there.
    pub gtt_used:      Option<u64>,
    /// The GTT total, in bytes.
    pub gtt_total:     Option<u64>
}

/// The telemetry snapshot of the machine.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Telemetry {
    /// The graphics card, when one answers.
    pub gpu: Option<GpuTelemetry>
}

/// Read the telemetry from a sysfs root, normally
/// `/sys/class/drm/card0/device`.
///
/// Every file is optional: a card that publishes only a part of the
/// sensors answers with the part it has, and a folder without sensors
/// answers the default — the absence of telemetry is an answer.
///
/// # Arguments
///
/// * `device_dir` — the device directory of the card.
#[must_use]
pub fn read(device_dir: &Path) -> Telemetry {
    let mut gpu = GpuTelemetry::default();
    for hwmon in hwmon_dirs(device_dir) {
        if gpu.temperature_c.is_none()
            && let Some(value) = read_u64(&hwmon.join("temp1_input"))
        {
            gpu.temperature_c = Some(value.to_f64().unwrap_or(0.0) / 1000.0);
        }
        if gpu.junction_c.is_none()
            && let Some(value) = read_u64(&hwmon.join("temp2_input"))
        {
            gpu.junction_c = Some(value.to_f64().unwrap_or(0.0) / 1000.0);
        }
        if gpu.power_w.is_none() {
            for name in ["power1_average", "power1_input"] {
                if let Some(microwatts) = read_u64(&hwmon.join(name)) {
                    gpu.power_w = Some(microwatts.to_f64().unwrap_or(0.0) / 1_000_000.0);
                    break;
                }
            }
        }
    }
    if gpu.busy.is_none() {
        gpu.busy = read_u64(&device_dir.join("gpu_busy_percent"))
            .map(|percent| percent.to_f64().unwrap_or(0.0) / 100.0);
    }
    if gpu.vram_used.is_none() {
        gpu.vram_used = read_u64(&device_dir.join("mem_info_vram_used"));
    }
    if gpu.vram_total.is_none() {
        gpu.vram_total = read_u64(&device_dir.join("mem_info_vram_total"));
    }
    if gpu.gtt_used.is_none() {
        gpu.gtt_used = read_u64(&device_dir.join("mem_info_gtt_used"));
    }
    if gpu.gtt_total.is_none() {
        gpu.gtt_total = read_u64(&device_dir.join("mem_info_gtt_total"));
    }
    if gpu == GpuTelemetry::default() {
        Telemetry::default()
    } else {
        Telemetry {
            gpu: Some(gpu)
        }
    }
}

/// The graphics card folders under `/sys/class/drm`, in card number
/// order.
///
/// A connector entry such as `card1-HDMI-A-1` is not a card, so it is
/// left out. Names without a number keep the lexicographic order after
/// the ones with it.
#[must_use]
pub fn card_dirs() -> Vec<PathBuf> {
    let mut cards = device_dirs("/sys/class/drm", |name| {
        name.starts_with("card") && !name.contains('-')
    });
    cards.sort_by(|a, b| card_number(a).cmp(&card_number(b)).then_with(|| a.cmp(b)));
    cards
}

/// The sorted device folders of one system directory, kept by name.
#[must_use]
pub fn device_dirs(dir: &str, keep: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = read_dir(dir) else {
        return Vec::new();
    };
    let mut devices: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(&keep)
        })
        .collect();
    devices.sort();
    devices
}

/// The number a card folder carries in its name, when it carries one.
fn card_number(path: &Path) -> Option<u32> {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("card"))
        .and_then(|number| number.parse().ok())
}

/// The first graphics card of the machine, as the kernel names it.
#[must_use]
pub fn first_device() -> Option<PathBuf> {
    card_dirs()
        .into_iter()
        .find(|card| card.join("device").exists())
        .map(|card| card.join("device"))
}

/// The hwmon folders of a device, sorted for stable answers.
fn hwmon_dirs(device_dir: &Path) -> Vec<PathBuf> {
    let hwmon = device_dir.join("hwmon");
    let mut dirs: Vec<PathBuf> = read_dir(hwmon).map_or_else(
        |_| Vec::new(),
        |entries| entries.flatten().map(|entry| entry.path()).collect()
    );
    dirs.sort();
    dirs
}

/// The u64 in a sysfs file, `None` when it cannot be read or parsed.
fn read_u64(path: &Path) -> Option<u64> {
    read_to_string(path).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use super::*;

    /// A fixture card: edge and junction temperatures, power, busy share,
    /// VRAM — the files the amdgpu driver writes. The folder goes away with
    /// the test.
    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::Builder::new()
            .prefix("xenon-telemetry-")
            .tempdir()
            .expect("the fixture is created");
        let root = dir.path();
        let hwmon = root.join("hwmon").join("hwmon0");
        create_dir_all(&hwmon).expect("the fixture is created");
        write(hwmon.join("temp1_input"), "61500").expect("temp1");
        write(hwmon.join("temp2_input"), "72300").expect("temp2");
        write(hwmon.join("power1_average"), "85000000").expect("power");
        write(root.join("gpu_busy_percent"), "42").expect("busy");
        write(root.join("mem_info_vram_used"), "1073741824").expect("vram used");
        write(root.join("mem_info_vram_total"), "137438953472").expect("vram total");
        write(root.join("mem_info_gtt_used"), "25831940096").expect("gtt used");
        write(root.join("mem_info_gtt_total"), "128849018880").expect("gtt total");
        dir
    }

    #[test]
    fn the_card_answers_degrees_watts_load_and_memory() {
        let device = fixture();
        let telemetry = read(device.path());
        let gpu = telemetry.gpu.expect("the card has telemetry");
        assert!((gpu.temperature_c.unwrap_or(0.0) - 61.5).abs() < 0.01);
        assert!((gpu.junction_c.unwrap_or(0.0) - 72.3).abs() < 0.01);
        assert!((gpu.power_w.unwrap_or(0.0) - 85.0).abs() < 0.01);
        assert!((gpu.busy.unwrap_or(0.0) - 0.42).abs() < 0.001);
        assert_eq!(gpu.vram_used, Some(1_073_741_824));
        assert_eq!(gpu.vram_total, Some(137_438_953_472));
        assert_eq!(gpu.gtt_used, Some(25_831_940_096));
        assert_eq!(gpu.gtt_total, Some(128_849_018_880));
    }

    #[test]
    fn an_empty_card_answers_nothing_without_an_error() {
        let dir = tempfile::Builder::new()
            .prefix("xenon-telemetry-empty-")
            .tempdir()
            .expect("the empty fixture");
        let telemetry = read(dir.path());
        assert_eq!(telemetry, Telemetry::default());
    }
}
