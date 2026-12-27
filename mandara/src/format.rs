// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The figures the views read: rates, counters, shares and ages as text.

use std::fmt::Write as _;

use num_traits::ToPrimitive;

use crate::{files::Status, mandara::plugin::host};

/// Whether the server serves at least one request right now.
pub fn active(status: &Status) -> bool {
    status.number("IN_FLIGHT") > 0.0 || status.number("QUEUED") > 0.0
}

/// The activity caption: how many chats run right now, and how many wait.
pub fn activity_caption(status: &Status) -> String {
    let chats = status.number("IN_FLIGHT").to_u32().unwrap_or(0);
    let queued = status.number("QUEUED").to_u32().unwrap_or(0);
    let plural = if chats == 1 { "chat" } else { "chats" };
    let mut text = format!("Working · {chats} {plural}");
    if queued > 0 {
        let kind = if queued == 1 { "request" } else { "requests" };
        let _ = write!(text, " · {queued} {kind} queued");
    }
    text
}

/// How long the oldest request in flight has been running.
pub fn busy_text(status: &Status) -> String {
    if !active(status) {
        return "—".to_string();
    }
    let secs = status.number("BUSY_FOR");
    if secs < 1.0 {
        return "just now".to_string();
    }
    if secs < 60.0 {
        format!("{secs:.0} s")
    } else if secs < 3600.0 {
        format!("{:.0} min", secs / 60.0)
    } else {
        format!("{:.0} h", secs / 3600.0)
    }
}

/// Whether the vision tower carries the model.
pub fn vision_text(status: &Status) -> String {
    if status.get("VISION") == "1" {
        "in use".to_string()
    } else {
        "not in use".to_string()
    }
}

/// The context a conversation holds right now, beside the window the model
/// carries: the live positions over the most one request may use. The KV pool
/// is a separate figure and lives on the status tab.
pub fn context_used(status: &Status) -> String {
    let window = status.number("CONTEXT");
    if window <= 0.0 {
        return "—".to_string();
    }
    let used = status.number("CONTEXT_USED");
    if used <= 0.0 {
        return format!("{} positions", grouped(&window.to_string()));
    }
    format!(
        "{} / {} positions",
        grouped(&used.to_string()),
        grouped(&window.to_string())
    )
}

/// The speculative drafter with the share of its tokens the engine
/// accepted, such as `mtp · 62%`.
pub fn drafter_text(status: &Status) -> String {
    let drafter = status.get("DRAFTER");
    if drafter.is_empty() {
        return "—".to_string();
    }
    let proposed = status.number("DRAFT_TOTAL");
    let accepted = status.number("DRAFT_ACCEPTED");
    if proposed <= 0.0 {
        return drafter.to_string();
    }
    format!("{drafter} · {:.0}%", accepted / proposed * 100.0)
}

/// The compaction count with the moment of the newest one, when the widget
/// timer saw it happen.
pub fn compactions_text(status: &Status) -> String {
    let count = status.number("COMPACT");
    if count <= 0.0 {
        return "none yet".to_string();
    }
    let count = grouped(&count.to_string());
    let ms = status.get("COMPACT_MS").parse::<u64>().unwrap_or(0);
    if ms > 0 {
        format!(
            "{count} · {} ago",
            ago(host::now_unix_ms().saturating_sub(ms))
        )
    } else {
        count
    }
}

/// The generated counter, or a dash.
pub fn generated(status: &Status) -> String {
    let generated = grouped(status.get("GENERATED"));
    if generated.is_empty() {
        "—".to_string()
    } else {
        generated
    }
}

/// The chats figure: in flight over the slots.
pub fn chats(status: &Status) -> String {
    format!(
        "{} / {}",
        or_zero(status.get("IN_FLIGHT")),
        or_dash(status.get("SLOTS"))
    )
}

/// The share one figure holds of another, as a percent, or a dash when the
/// total is unknown.
pub fn share(used: f64, total: f64) -> String {
    if total <= 0.0 {
        return "—".to_string();
    }
    format!("{:.0}%", used / total * 100.0)
}

/// The KV share as a percent.
pub fn kv_share(status: &Status) -> String {
    share(status.number("KV_USED"), status.number("KV_TOTAL"))
}

/// An empty value reads as a dash.
pub const fn or_dash(value: &str) -> &str {
    if value.is_empty() { "—" } else { value }
}

/// "0" for an empty count.
pub const fn or_zero(value: &str) -> &str {
    if value.is_empty() { "0" } else { value }
}

/// A rate with its unit.
pub fn rate(value: &str) -> String {
    if value.is_empty() {
        "—".to_string()
    } else {
        format!("{value} tok/s")
    }
}

/// The speed of the window that just ran as a row value: a dash while the
/// server serves no request.
pub fn rate_now(status: &Status, key: &str) -> String {
    if active(status) {
        rate(status.get(key))
    } else {
        "—".to_string()
    }
}

/// The lifetime average of a rate as a row value: one stable figure that
/// reads as a dash only until the engine holds no seconds yet.
pub fn rate_avg(status: &Status, key: &str) -> String {
    rate(status.get(key))
}

/// Digits with thousands separators.
pub fn grouped(value: &str) -> String {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (index, letter) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            out.push(',');
        }
        out.push(letter);
    }
    out.chars().rev().collect()
}

/// A counter grouped with thousands separators, or a dash when unknown.
pub fn counter_grouped(status: &Status, key: &str) -> String {
    let grouped = grouped(status.get(key));
    if grouped.is_empty() {
        "—".to_string()
    } else {
        grouped
    }
}

/// The seconds or minutes an age reads as.
pub fn ago(ms: u64) -> String {
    if ms < 60_000 {
        format!("{} s", ms / 1000)
    } else if ms < 3_600_000 {
        format!("{} min", ms / 60_000)
    } else {
        format!("{} h", ms / 3_600_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status_with(pairs: &[(&str, &str)]) -> Status {
        let text = pairs
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join("\n");
        Status::parse(&text)
    }

    #[test]
    fn the_context_row_shows_the_live_positions_over_the_window() {
        let status = status_with(&[("CONTEXT_USED", "74444"), ("CONTEXT", "262144")]);
        assert_eq!(context_used(&status), "74,444 / 262,144 positions");
    }

    #[test]
    fn the_context_row_shows_only_the_window_when_no_context_is_held() {
        let status = status_with(&[("CONTEXT", "262144")]);
        assert_eq!(context_used(&status), "262,144 positions");
    }

    #[test]
    fn the_context_row_dashes_an_unknown_window() {
        let status = status_with(&[]);
        assert_eq!(context_used(&status), "—");
    }

    #[test]
    fn the_window_row_shows_the_speed_of_the_window_that_ran() {
        let status = status_with(&[("IN_FLIGHT", "1"), ("DECODE_TOK_S", "114.3")]);
        assert_eq!(rate_now(&status, "DECODE_TOK_S"), "114.3 tok/s");
    }

    #[test]
    fn the_window_row_dashes_an_idle_server() {
        let status = status_with(&[("IN_FLIGHT", "0"), ("DECODE_TOK_S", "114.3")]);
        assert_eq!(rate_now(&status, "DECODE_TOK_S"), "—");
    }

    #[test]
    fn the_average_row_shows_the_lifetime_average() {
        let status = status_with(&[("DECODE_AVG_TOK_S", "86.9"), ("PROMPT_AVG_TOK_S", "2254.1")]);
        assert_eq!(rate_avg(&status, "DECODE_AVG_TOK_S"), "86.9 tok/s");
        assert_eq!(rate_avg(&status, "PROMPT_AVG_TOK_S"), "2254.1 tok/s");
    }

    #[test]
    fn the_average_row_dashes_a_rate_the_engine_never_held() {
        let status = status_with(&[]);
        assert_eq!(rate_avg(&status, "DECODE_AVG_TOK_S"), "—");
    }

    #[test]
    fn the_drafter_row_carries_the_accepted_share() {
        let status = status_with(&[
            ("DRAFTER", "mtp"),
            ("DRAFT_TOTAL", "100"),
            ("DRAFT_ACCEPTED", "62")
        ]);
        assert_eq!(drafter_text(&status), "mtp · 62%");
    }

    #[test]
    fn the_drafter_row_drops_the_share_when_nothing_was_drafted() {
        let status = status_with(&[("DRAFTER", "mtp")]);
        assert_eq!(drafter_text(&status), "mtp");
    }

    #[test]
    fn the_drafter_row_dashes_a_missing_drafter() {
        let status = status_with(&[]);
        assert_eq!(drafter_text(&status), "—");
    }

    #[test]
    fn the_compactions_row_names_none_until_one_happens() {
        let status = status_with(&[]);
        assert_eq!(compactions_text(&status), "none yet");
    }

    #[test]
    fn the_compactions_row_shows_the_count_without_a_moment() {
        let status = status_with(&[("COMPACT", "38"), ("COMPACT_MS", "0")]);
        assert_eq!(compactions_text(&status), "38");
    }

    #[test]
    fn the_share_reads_a_percent_and_dashes_an_unknown_total() {
        assert_eq!(share(65_536.0, 262_144.0), "25%");
        assert_eq!(share(1.0, 0.0), "—");
    }

    #[test]
    fn the_busy_row_dashes_an_idle_server() {
        let status = status_with(&[("IN_FLIGHT", "0"), ("QUEUED", "0")]);
        assert_eq!(busy_text(&status), "—");
    }

    #[test]
    fn the_busy_row_reads_the_age_of_the_oldest_request() {
        let status = status_with(&[("IN_FLIGHT", "1"), ("BUSY_FOR", "75")]);
        assert_eq!(busy_text(&status), "1 min");
    }
}
