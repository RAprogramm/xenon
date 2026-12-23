// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The host GPU sensors: the figures that say whether the machine gave the
//! engine the whole GPU.
//!
//! The amdgpu driver publishes the busy share in the card's device directory
//! and the power cap in the hwmon folder of the same device. Every figure is
//! optional: a kernel that does not publish one reads as `None`, never as an
//! error.

use std::{
    fs::{read_dir, read_to_string},
    path::{Path, PathBuf}
};

use num_traits::ToPrimitive;

/// The sensor figures of one graphics card.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sensors {
    /// The share of the GPU that is busy, in percent.
    pub busy_percent: Option<u32>,
    /// The power cap of the card, in watts.
    pub power_cap_w:  Option<f64>
}

/// Read the sensors of a card from its device directory.
///
/// Every figure is optional: a missing file reads as `None`.
///
/// # Arguments
///
/// * `device_dir` — the device directory of the card, such as
///   `/sys/class/drm/card1/device`.
#[must_use]
pub fn read(device_dir: &Path) -> Sensors {
    Sensors {
        busy_percent: read_u32(&device_dir.join("gpu_busy_percent")),
        power_cap_w:  power_cap_w(device_dir)
    }
}

/// The sensors of the first graphics card of the machine.
#[must_use]
pub fn machine() -> Sensors {
    fleet_models::telemetry::first_device().map_or_else(Sensors::default, |dir| read(&dir))
}

/// The power cap of the card in watts, from the first hwmon folder that
/// publishes `power1_cap`. The hwmon sysfs counts power in microwatts.
fn power_cap_w(device_dir: &Path) -> Option<f64> {
    let hwmon = device_dir.join("hwmon");
    let Ok(entries) = read_dir(&hwmon) else {
        return None;
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    dirs.sort();
    dirs.iter()
        .find_map(|dir| read_u64(&dir.join("power1_cap")))
        .and_then(|microwatts| microwatts.to_f64())
        .map(|microwatts| microwatts / 1_000_000.0)
}

/// The number in a sysfs file, `None` when it cannot be read or parsed.
fn read_u32(path: &Path) -> Option<u32> {
    read_to_string(path).ok()?.trim().parse().ok()
}

/// The number in a sysfs file, `None` when it cannot be read or parsed.
fn read_u64(path: &Path) -> Option<u64> {
    read_to_string(path).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use super::*;

    /// A fixture card: the busy share in the device directory and the power
    /// cap in the hwmon folder, the two files the amdgpu driver writes. The
    /// folder goes away with the test.
    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::Builder::new()
            .prefix("xenon-sensors-")
            .tempdir()
            .expect("the fixture is created");
        let root = dir.path();
        write(root.join("gpu_busy_percent"), "42").expect("busy");
        let hwmon = root.join("hwmon").join("hwmon0");
        create_dir_all(&hwmon).expect("the hwmon folder");
        write(hwmon.join("power1_cap"), "140000000").expect("cap");
        dir
    }

    #[test]
    fn the_card_answers_busy_and_power_cap() {
        let card = fixture();
        let sensors = read(card.path());
        assert_eq!(sensors.busy_percent, Some(42));
        assert!((sensors.power_cap_w.unwrap_or(0.0) - 140.0).abs() < 0.01);
    }

    #[test]
    fn an_absent_figure_reads_as_none_without_an_error() {
        let dir = tempfile::Builder::new()
            .prefix("xenon-sensors-empty-")
            .tempdir()
            .expect("the empty fixture");
        assert_eq!(read(dir.path()), Sensors::default());
    }
}
