// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Number formatting with thousands separators.

/// Format a number with thousands separators.
///
/// Every command formats its big numbers through this one helper, so the
/// whole CLI reads the same.
///
/// # Arguments
///
/// * `n` — the number to format.
#[must_use]
pub fn fmt_num(n: u64) -> String {
    group_digits(&n.to_string())
}

/// Format a whole-number counter that arrives as `f64` with thousands
/// separators.
///
/// The engine reports its token counters as floating-point numbers; the
/// value rounds to the nearest whole token before grouping.
///
/// # Arguments
///
/// * `n` — the counter to format.
#[must_use]
pub fn fmt_count(n: f64) -> String {
    group_digits(&format!("{n:.0}"))
}

/// Insert thousands separators into a string of digits.
fn group_digits(digits: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = digits.chars().rev().collect();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && i % 3 == 0 {
            result.push(',');
        }
        result.push(*c);
    }
    result.chars().rev().collect()
}
