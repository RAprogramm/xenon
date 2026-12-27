// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The engine metrics of the server report: the context, the chats, the
//! decode and prompt speeds, the KV cache fill, and the counters the short
//! report leaves out.

use crate::{
    cli::output::{ColorScheme, MARKER_OK, MARKER_WARN, field, fmt_count, fmt_num},
    server::{metrics::trend, status::output::StatusOutput}
};

impl StatusOutput {
    /// The context the engine was started with.
    pub(super) fn context_line(&self) -> Option<String> {
        let ctx = self.context?;
        let vision = self.vision.map_or_else(String::new, |on| {
            format!(" · vision {}", if on { "on" } else { "off" })
        });
        Some(format!("{} tokens{vision}", fmt_num(ctx)))
    }

    /// The chats the engine serves right now, with the state symbol.
    pub(super) fn chats_line(&self, colors: &ColorScheme) -> Option<String> {
        let slots = self.slots?;
        let in_flight = self.in_flight.unwrap_or(0);
        let queued = self.queued.unwrap_or(0);
        let waiting = if queued > 0 {
            format!(" · {queued} waiting")
        } else {
            String::new()
        };
        let text = format!("{in_flight} of {slots} in use{waiting}");
        Some(if in_flight > 0 || queued > 0 {
            format!("{} {text}", colors.colorize("yellow", MARKER_WARN))
        } else {
            format!("{} {text}", colors.colorize("green", MARKER_OK))
        })
    }

    /// The decode speed the engine reports since its start, with the trend
    /// against the journal when the history has one.
    pub(super) fn decode_line(&self, colors: &ColorScheme) -> Option<String> {
        let tok_s = self.metrics.decode_tok_s?;
        let mut text = format!("{tok_s:.1} tok/s average");
        if let Some(trend) = trend(self) {
            text.push_str(" · ");
            text.push_str(&trend);
        }
        Some(format!("{} {text}", colors.colorize("green", MARKER_OK)))
    }

    /// The prompt and generated counters with the prefill speed.
    pub(super) fn served_line(&self, colors: &ColorScheme) -> Option<String> {
        let (prompt_tok_s, prompt_total, gen_total) = (
            self.metrics.prompt_tok_s?,
            self.metrics.prompt_tokens_total?,
            self.metrics.generated_tokens_total?
        );
        Some(format!(
            "{mark} {prompts} prompt at {rate:.0} tok/s · {generated} generated",
            mark = colors.colorize("green", MARKER_OK),
            prompts = fmt_count(prompt_total),
            rate = prompt_tok_s,
            generated = fmt_count(gen_total)
        ))
    }

    /// The KV cache fill level, with the state symbol and the 70/90 colors.
    pub(super) fn kv_cache_line(&self, colors: &ColorScheme) -> Option<String> {
        let kv_type = self.kv_cache_type.as_deref()?;
        let pool = self.kv_pool_positions?;
        let Some(used) = self.metrics.kv_used_positions else {
            let text = format!("{kv_type} · pool {} positions", fmt_num(pool));
            return Some(format!("{} {text}", colors.colorize("green", MARKER_OK)));
        };
        let percent = self.kv_percent().unwrap_or(0);
        let text = format!(
            "{kv_type} · {used} of {pool} positions ({percent}%)",
            used = fmt_num(used),
            pool = fmt_num(pool)
        );
        Some(match percent {
            0..=69 => format!("{} {text}", colors.colorize("green", MARKER_OK)),
            70..=89 => format!("{} {text}", colors.colorize("yellow", MARKER_WARN)),
            _ => format!("{} {text}", colors.colorize("red", MARKER_WARN))
        })
    }

    /// The counters the short report leaves out.
    pub(super) fn push_detailed_fields(&self) {
        if let Some(total) = self.metrics.prompt_tokens_total {
            field("Prompt", &format!("{} tokens", fmt_count(total)));
        }
        if let Some(total) = self.metrics.generated_tokens_total {
            field("Generated", &format!("{} tokens", fmt_count(total)));
        }
        if !self.npu_sidecars.is_empty() {
            field("NPU sidecars", &self.npu_sidecars.join(", "));
        }
        if let Some(freshness) = &self.weights_freshness {
            field("Weights", freshness);
        }
    }
}
