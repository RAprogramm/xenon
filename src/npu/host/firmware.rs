// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Firmware and fabric clock state of the NPU cards.

/// Report the firmware the NPU needs.
pub fn print_firmware() {
    use crate::cli::output::{field, scheme};
    let colors = scheme();

    let firmware_dir = "/lib/firmware/amdnpu";
    if !std::path::Path::new(firmware_dir).exists() {
        field(
            "Firmware",
            &colors.colorize("red", "missing — install linux-firmware")
        );
        return;
    }

    let count = count_files(firmware_dir);
    field(
        "Firmware",
        &if count == 0 {
            colors.colorize(
                "red",
                &format!("empty — {firmware_dir} holds no firmware, install linux-firmware")
            )
        } else {
            colors.colorize(
                "green",
                &format!("present — {count} files under {firmware_dir}")
            )
        }
    );
}

/// Count the files under a folder, at every depth.
///
/// The NPU firmware sits in per-device subfolders, so a top-level count
/// reads zero even when the driver's firmware is all there.
fn count_files(root: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else {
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
    crate::system::machine::card_dirs()
        .into_iter()
        .find_map(|card| std::fs::read_to_string(card.join("device").join(name)).ok())
}

/// One level of the fabric clock control, parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FclkLevel {
    /// The index of the level, as the control numbers it.
    level:    u32,
    /// The clock the level runs at, in megahertz.
    mhz:      u32,
    /// Whether the control marks this level as the one in use.
    pub held: bool
}

/// Parse one line of the `pp_dpm_fclk` control, such as `7: 2000Mhz *`.
#[must_use]
fn parse_fclk_line(line: &str) -> Option<FclkLevel> {
    let (number, rest) = line.split_once(':')?;
    let level: u32 = number.trim().parse().ok()?;
    let held = rest.contains('*');
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let mhz: u32 = digits.parse().ok()?;
    Some(FclkLevel {
        level,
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

/// Report the fabric clock the NPU needs.
///
/// `pp_dpm_fclk` lists the levels one per line and marks the level in use with
/// `*`; the NPU needs the last, highest level marked.
pub fn print_fabric_clock(top: Option<FclkLevel>) {
    let perf = first_card_sysfs_file("power_dpm_force_performance_level")
        .map(|text| text.trim().to_string());

    let colors = crate::cli::output::scheme();
    let fabric_status = top.map_or_else(
        || colors.colorize("red", "no control under /sys/class/drm"),
        |top| {
            if top.held {
                colors.colorize("green", &format!("held at {} MHz", top.mhz))
            } else {
                let perf_text = perf
                    .filter(|perf| !perf.is_empty())
                    .unwrap_or_else(|| "unknown".to_string());
                colors.colorize(
                    "yellow",
                    &format!(
                        "{perf_text}, top level {} MHz not marked — the GPU and the NPU together need it held, or the server refuses to load the NPU model",
                        top.mhz
                    ),
                )
            }
        },
    );
    crate::cli::output::field("Fabric clock", &fabric_status);
}

#[cfg(test)]
mod tests {
    use super::{FclkLevel, parse_fclk_line};

    #[test]
    fn a_marked_fclk_line_reads_as_held() {
        assert_eq!(
            parse_fclk_line("7: 2000Mhz *"),
            Some(FclkLevel {
                level: 7,
                mhz:   2000,
                held:  true
            })
        );
    }

    #[test]
    fn an_unmarked_fclk_line_reads_as_not_held() {
        assert_eq!(
            parse_fclk_line("6: 1850Mhz "),
            Some(FclkLevel {
                level: 6,
                mhz:   1850,
                held:  false
            })
        );
    }

    #[test]
    fn a_line_without_a_level_reads_as_nothing() {
        assert_eq!(parse_fclk_line("2000Mhz"), None);
    }
}
