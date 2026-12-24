// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The rate sample the widget carries between refreshes: the counters of the
//! window that just ran, and the moment of the newest KV compaction.

use std::fs::read_to_string;

use xenon_models::rates;

use super::{
    document::{decimal, put, show},
    now_ms
};
use crate::{error::AppResult, paths::write_atomic, server};

/// The current decode and prompt rates: the tokens each counter gained
/// since the previous refresh, over the engine seconds it gained. The
/// server's own rates are a lifetime average and stale the moment the
/// server idles; the delta is the speed of the window that just ran. Empty
/// until two refreshes hold a window, and empty after a restart resets the
/// counters. Along with them, the moment of the newest KV compaction.
pub fn current_rates(
    status: &server::status::StatusOutput
) -> AppResult<(String, String, String)> {
    let decode_tokens = status.metrics.generated_tokens_total;
    let prompt_tokens = status.metrics.prompt_tokens_total;
    let dir = server::widget_dir();
    let previous = read_to_string(dir.join("rate.env")).unwrap_or_default();
    let previous = rates::rates_of(&previous);
    let decode = rates::rate_since(
        decode_tokens,
        status.metrics.decode_seconds_total,
        rates::number_of(&previous, "DECODE_TOKENS"),
        rates::number_of(&previous, "DECODE_SECONDS")
    );
    let prompt = rates::prompt_window(
        prompt_tokens,
        status.metrics.prompt_seconds_total,
        rates::number_of(&previous, "PROMPT_TOKENS"),
        rates::number_of(&previous, "PROMPT_SECONDS"),
        rates::number_of(&previous, "PROMPT_RATE")
    );
    let (compact_total, compact_ms) =
        compact_counters(status.metrics.compact_total, &previous, now_ms());
    let mut sample = String::new();
    put(&mut sample, "DECODE_TOKENS", &show(decode_tokens.as_ref()));
    put(
        &mut sample,
        "DECODE_SECONDS",
        &show(status.metrics.decode_seconds_total.as_ref())
    );
    put(&mut sample, "PROMPT_TOKENS", &show(prompt_tokens.as_ref()));
    put(
        &mut sample,
        "PROMPT_SECONDS",
        &show(status.metrics.prompt_seconds_total.as_ref())
    );
    put(&mut sample, "PROMPT_RATE", &decimal(prompt));
    put(&mut sample, "COMPACT_TOTAL", &compact_total);
    put(&mut sample, "COMPACT_MS", &compact_ms);
    write_atomic(&dir.join("rate.env"), &sample)?;
    Ok((decimal(decode), decimal(prompt), compact_ms))
}

/// The compaction counters of one refresh and the moment of the newest
/// compaction, both as the strings the sample stores.
pub fn compact_counters(
    cur: Option<u64>,
    previous: &std::collections::HashMap<String, String>,
    now: u64
) -> (String, String) {
    let Some(cur) = cur else {
        return (
            previous.get("COMPACT_TOTAL").cloned().unwrap_or_default(),
            previous.get("COMPACT_MS").cloned().unwrap_or_default()
        );
    };
    let counter = |key: &str| previous.get(key).and_then(|value| value.parse().ok());
    let moment = rates::compact_moment(cur, counter("COMPACT_TOTAL"), counter("COMPACT_MS"), now);
    (cur.to_string(), moment.to_string())
}
