// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Live sensor readings for the hardware cards.
//!
//! The CPU clock comes from cpufreq, the package temperature from the
//! k10temp hwmon, and the busy share from the delta between two
//! `/proc/stat` samples. Each reader answers `None` when the kernel
//! exposes no source.

use std::{cell::Cell, fs, path::Path};

thread_local! {
    static PREV_TICK: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

/// The current CPU clock in MHz, from the first core's cpufreq.
#[must_use]
pub fn cpu_clock_mhz() -> Option<f64> {
    let khz = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()?;
    Some(khz / 1000.0)
}

/// The CPU package temperature in °C, from the k10temp or zenpower
/// hwmon, whichever the kernel names.
#[must_use]
pub fn cpu_temp_c() -> Option<f64> {
    let entries = fs::read_dir(Path::new("/sys/class/hwmon")).ok()?;
    for entry in entries.flatten() {
        let name = fs::read_to_string(entry.path().join("name"))
            .map_or_else(|_| String::new(), |text| text.trim().to_string());
        if name != "k10temp" && name != "zenpower" {
            continue;
        }
        if let Some(value) = fs::read_to_string(entry.path().join("temp1_input"))
            .ok()
            .and_then(|text| text.trim().parse::<f64>().ok())
        {
            return Some(value / 1000.0);
        }
    }
    None
}

/// The GPU core clock in MHz, from the amdgpu hwmon's `freq1_input`.
#[must_use]
pub fn gpu_clock_mhz() -> Option<f64> {
    let entries = fs::read_dir(Path::new("/sys/class/hwmon")).ok()?;
    for entry in entries.flatten() {
        let name = fs::read_to_string(entry.path().join("name"))
            .map_or_else(|_| String::new(), |text| text.trim().to_string());
        if name != "amdgpu" {
            continue;
        }
        if let Some(hz) = fs::read_to_string(entry.path().join("freq1_input"))
            .ok()
            .and_then(|text| text.trim().parse::<f64>().ok())
        {
            return Some(hz / 1_000_000.0);
        }
    }
    None
}

/// The busy share of all cores in 0.0–1.0, from the delta between the
/// previous call and this one. The first call of a thread answers `None`:
/// one sample carries no rate.
#[must_use]
pub fn cpu_busy() -> Option<f64> {
    let stat = fs::read_to_string("/proc/stat").ok()?;
    let first = stat.lines().next()?;
    let mut nums = first
        .split_whitespace()
        .skip(1)
        .filter_map(|field| field.parse::<u64>().ok());
    let user = nums.next()?;
    let nice = nums.next().unwrap_or(0);
    let system = nums.next()?;
    let idle = nums.next()? + nums.next().unwrap_or(0);
    let total = user + nice + system + idle + nums.sum::<u64>();
    let previous = PREV_TICK.with(Cell::get);
    PREV_TICK.with(|cell| cell.set(Some((total, idle))));
    let (previous_total, previous_idle) = previous?;
    let busy_total = total.saturating_sub(previous_total);
    if busy_total == 0 {
        return None;
    }
    let idle_delta = idle.saturating_sub(previous_idle);
    let idle_share = f64::from(u32::try_from(idle_delta).unwrap_or(u32::MAX))
        / f64::from(u32::try_from(busy_total).unwrap_or(u32::MAX));
    Some(1.0 - idle_share)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_cpu_clock_reads_a_positive_megahertz_figure() {
        if std::path::Path::new("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq").exists() {
            let mhz = super::cpu_clock_mhz().expect("a cpufreq source");
            assert!(mhz > 0.0);
        }
    }

    #[test]
    fn the_busy_share_needs_two_samples_and_stays_in_range() {
        super::PREV_TICK.with(|cell| cell.set(None));
        let first = super::cpu_busy();
        let second = super::cpu_busy();
        if first.is_none() {
            assert!(
                second.is_some(),
                "the second call answers: two samples make a rate"
            );
        }
        for share in [first, second].into_iter().flatten() {
            assert!((0.0..=1.0).contains(&share));
        }
    }
}
