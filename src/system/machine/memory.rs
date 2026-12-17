// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Reading the memory from `/proc/meminfo`.

use super::info::MemoryInfo;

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
