// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The rate windows: the speed of the stretch that just ran, not the
//! lifetime average.
//!
//! The engine's counters are totals; the rate of a window is the gain over
//! the engine seconds of the same window. Prefill is a burst at the start
//! of a request and decode-only windows follow it for minutes, so the
//! prompt rate carries the last measured rate forward while the engine
//! idles. The engine's compaction counters carry no timestamps, so the
//! moment of the newest compaction is measured client side: the refresh
//! that sees the sum grow stamps the moment.

use std::{collections::HashMap, hash::BuildHasher};

/// The `KEY=value` pairs of a document, empty when it is missing.
#[must_use]
pub fn rates_of(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// The number behind `key`, not a number when it is missing or malformed.
#[must_use]
pub fn number_of<S: BuildHasher>(values: &HashMap<String, String, S>, key: &str) -> f64 {
    values
        .get(key)
        .and_then(|value| value.parse().ok())
        .unwrap_or(f64::NAN)
}

/// The lifetime average: the total tokens over the total engine seconds.
/// `None` when the engine holds no seconds yet.
#[must_use]
pub fn average(tokens: Option<f64>, seconds: Option<f64>) -> Option<f64> {
    let (tokens, seconds) = (tokens?, seconds?);
    (seconds > 0.001).then_some(tokens / seconds)
}

/// The rate of a window: the tokens gained over the seconds gained. `None`
/// when the window holds no gain, or the counters moved backwards.
#[must_use]
pub fn rate_since(
    cur_tokens: Option<f64>,
    cur_seconds: Option<f64>,
    prev_tokens: f64,
    prev_seconds: f64
) -> Option<f64> {
    let (cur_tokens, cur_seconds) = (cur_tokens?, cur_seconds?);
    let gained_tokens = cur_tokens - prev_tokens;
    let gained_seconds = cur_seconds - prev_seconds;
    if gained_seconds > 0.001 && gained_tokens >= 0.0 {
        Some(gained_tokens / gained_seconds)
    } else {
        None
    }
}

/// The prompt rate of one window, carrying the last measured rate forward
/// when the window holds no prompt work.
///
/// A strict window reads as no data during decode-only stretches and the
/// panel shows a dash although the server prefilled recently; the carried
/// rate is the speed of the last prefill that ran. A counter that moved
/// backwards — a server restart — drops the carried rate, so a stale value
/// never outlives the run that measured it.
#[must_use]
pub fn prompt_window(
    cur_tokens: Option<f64>,
    cur_seconds: Option<f64>,
    prev_tokens: f64,
    prev_seconds: f64,
    carried: f64
) -> Option<f64> {
    if let Some(rate) = rate_since(cur_tokens, cur_seconds, prev_tokens, prev_seconds) {
        return Some(rate);
    }
    let restarted = cur_tokens.is_some_and(|cur| cur < prev_tokens);
    (cur_tokens.is_some() && !restarted && carried.is_finite()).then_some(carried)
}

/// The moment of the newest compaction in milliseconds since the epoch, or
/// 0 when the engine never compacted or the moment is unknown.
///
/// The counters carry no timestamps: the refresh that sees the sum grow is
/// the moment it last compacted. A sum that moves backwards — an engine
/// restart — clears the moment, and a first observation of a sum that is
/// already up records no moment rather than a false one.
#[must_use]
pub fn compact_moment(
    cur_total: u64,
    prev_total: Option<u64>,
    prev_ms: Option<u64>,
    now: u64
) -> u64 {
    let Some(prev_total) = prev_total else {
        return 0;
    };
    match cur_total.cmp(&prev_total) {
        std::cmp::Ordering::Less => 0,
        std::cmp::Ordering::Greater => now,
        std::cmp::Ordering::Equal => prev_ms.unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAN: f64 = f64::NAN;

    #[test]
    fn a_window_with_prompt_work_rates_it() {
        let rate = prompt_window(Some(200.0), Some(2.0), 100.0, 1.0, NAN);
        assert!((rate.unwrap_or(0.0) - 100.0).abs() < 0.001);
    }

    #[test]
    fn a_decode_only_window_carries_the_last_prefill() {
        let rate = prompt_window(Some(200.0), Some(2.0), 200.0, 2.0, 883.7);
        assert!((rate.unwrap_or(0.0) - 883.7).abs() < 0.001);
    }

    #[test]
    fn a_restart_drops_the_carried_prefill() {
        let rate = prompt_window(Some(10.0), Some(0.1), 200.0, 2.0, 883.7);
        assert_eq!(rate, None);
    }

    #[test]
    fn an_unknown_counter_rates_nothing() {
        let rate = prompt_window(None, None, NAN, NAN, 883.7);
        assert_eq!(rate, None);
    }

    #[test]
    fn a_first_run_with_no_carry_rates_nothing() {
        let rate = prompt_window(Some(200.0), Some(2.0), NAN, NAN, NAN);
        assert_eq!(rate, None);
    }

    #[test]
    fn a_first_observation_records_no_compaction_moment() {
        assert_eq!(compact_moment(39, None, None, 1000), 0);
    }

    #[test]
    fn an_unchanged_sum_keeps_its_moment() {
        assert_eq!(compact_moment(39, Some(39), Some(500), 1000), 500);
    }

    #[test]
    fn a_grown_sum_stamps_the_refresh() {
        assert_eq!(compact_moment(40, Some(39), Some(500), 1000), 1000);
    }

    #[test]
    fn a_restart_clears_the_moment() {
        assert_eq!(compact_moment(3, Some(39), Some(500), 1000), 0);
    }

    #[test]
    fn rates_of_reads_key_value_lines() {
        let rates = rates_of("DECODE_TOKENS=100\nDECODE_SECONDS=2\n");
        assert_eq!(number_of(&rates, "DECODE_TOKENS"), 100.0);
        assert_eq!(number_of(&rates, "DECODE_SECONDS"), 2.0);
    }

    #[test]
    fn a_window_with_decode_work_rates_it() {
        let rate = rate_since(Some(300.0), Some(3.0), 100.0, 1.0);
        assert!((rate.unwrap_or(0.0) - 100.0).abs() < 0.001);
    }

    #[test]
    fn a_backwards_counter_rates_nothing() {
        let rate = rate_since(Some(50.0), Some(3.0), 100.0, 1.0);
        assert_eq!(rate, None);
    }
}
