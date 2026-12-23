// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Reading the memory from `/proc/meminfo`.

use std::fs::read_to_string;

use super::info::MemoryInfo;

/// The memory of the machine.
///
/// # Returns
///
/// The memory the kernel reports.
#[must_use]
pub fn memory() -> MemoryInfo {
    let mut total = 0;
    let mut available = 0;
    let mut swap = 0;
    if let Ok(content) = read_to_string("/proc/meminfo") {
        for line in content.lines() {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let Some(kib) = value
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<u64>().ok())
            else {
                continue;
            };
            match name.trim() {
                "MemTotal" => total = kib,
                "MemAvailable" => available = kib,
                "SwapTotal" => swap = kib,
                _ => {}
            }
        }
    }
    MemoryInfo {
        total:     total.saturating_mul(1024),
        available: available.saturating_mul(1024),
        swap:      swap.saturating_mul(1024)
    }
}
