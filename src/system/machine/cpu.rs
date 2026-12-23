// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Reading the processor from `/proc/cpuinfo`.

use std::fs::read_to_string;

use super::info::CpuInfo;

/// The processor of the machine.
///
/// # Returns
///
/// The processor the kernel reports.
#[must_use]
pub fn cpu() -> CpuInfo {
    let content = read_to_string("/proc/cpuinfo").unwrap_or_default();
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
