// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Firmware and fabric clock state of the NPU cards.

use std::fs::{read_dir, read_to_string};

use crate::system::machine::card_dirs;

/// The state of the firmware the NPU needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareState {
    /// The firmware folder is absent.
    Missing,
    /// The firmware folder holds no files.
    Empty,
    /// The number of firmware files on disk.
    Present(usize)
}

/// Read the firmware state the NPU needs.
#[must_use]
pub fn firmware_state() -> FirmwareState {
    let firmware_dir = "/lib/firmware/amdnpu";
    if !std::path::Path::new(firmware_dir).exists() {
        return FirmwareState::Missing;
    }
    match count_files(firmware_dir) {
        0 => FirmwareState::Empty,
        count => FirmwareState::Present(count)
    }
}

/// The performance level the cards report, when any card does.
#[must_use]
pub fn fabric_clock_performance() -> Option<String> {
    first_card_sysfs_file("power_dpm_force_performance_level").map(|text| text.trim().to_string())
}

/// Count the files under a folder, at every depth.
///
/// The NPU firmware sits in per-device subfolders, so a top-level count
/// reads zero even when the driver's firmware is all there.
fn count_files(root: &str) -> usize {
    let Ok(entries) = read_dir(root) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            total += count_files(&entry.path().to_string_lossy());
        } else {
            total += 1;
        }
    }
    total
}

/// Read one control of the cards the machine reports.
///
/// # Arguments
///
/// * `name` — the file inside the card's `device` folder, `pp_dpm_fclk` for the
///   fabric clock.
///
/// # Returns
///
/// The contents of the file of the first card that has it, or `None` when no
/// card does.
fn first_card_sysfs_file(name: &str) -> Option<String> {
    card_dirs()
        .into_iter()
        .find_map(|card| read_to_string(card.join("device").join(name)).ok())
}

/// One level of the fabric clock control, parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FclkLevel {
    /// The clock the level runs at, in megahertz.
    pub mhz:  u32,
    /// Whether the control marks this level as the one in use.
    pub held: bool
}

/// Parse one line of the `pp_dpm_fclk` control, such as `7: 2000Mhz *`.
#[must_use]
fn parse_fclk_line(line: &str) -> Option<FclkLevel> {
    let (number, rest) = line.split_once(':')?;
    number.trim().parse::<u32>().ok()?;
    let held = rest.contains('*');
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let mhz: u32 = digits.parse().ok()?;
    Some(FclkLevel {
        mhz,
        held
    })
}

/// The highest level the fabric clock control lists, when it answers.
#[must_use]
pub fn fabric_clock_top() -> Option<FclkLevel> {
    first_card_sysfs_file("pp_dpm_fclk")
        .and_then(|text| text.lines().last().and_then(parse_fclk_line))
}

#[cfg(test)]
mod tests {
    use super::{FclkLevel, parse_fclk_line};

    #[test]
    fn a_marked_fclk_line_reads_as_held() {
        assert_eq!(
            parse_fclk_line("7: 2000Mhz *"),
            Some(FclkLevel {
                mhz:  2000,
                held: true
            })
        );
    }

    #[test]
    fn an_unmarked_fclk_line_reads_as_not_held() {
        assert_eq!(
            parse_fclk_line("6: 1850Mhz "),
            Some(FclkLevel {
                mhz:  1850,
                held: false
            })
        );
    }

    #[test]
    fn a_line_without_a_level_reads_as_nothing() {
        assert_eq!(parse_fclk_line("2000Mhz"), None);
    }
}
