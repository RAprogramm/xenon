// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The engine metrics of the server report: the context, the chats, the
//! decode and prompt speeds, the KV cache fill, and the counters the short
//! report leaves out.

use crate::{
    cli::output::{ColorScheme, MARKER_OK, MARKER_WARN, field, fmt_count, fmt_num},
    server::{metrics::trend, status::output::StatusOutput},
    size::gib_of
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
    ///
    /// A Loom program's pool is the program's own, not a halogen
    /// checkpoint's, so the line names it the program's pool.
    pub(super) fn kv_cache_line(&self, colors: &ColorScheme) -> Option<String> {
        let kv_type = self.kv_cache_type.as_deref()?;
        let pool = self.kv_pool_positions?;
        let Some(used) = self.metrics.kv_used_positions else {
            let text = if self.serving_loom() {
                format!("{kv_type} · program pool {} positions", fmt_num(pool))
            } else {
                format!("{kv_type} · pool {} positions", fmt_num(pool))
            };
            return Some(format!("{} {text}", colors.colorize("green", MARKER_OK)));
        };
        let percent = self.kv_percent().unwrap_or(0);
        let text = if self.serving_loom() {
            format!(
                "{kv_type} · program pool {used} of {pool} positions ({percent}%)",
                used = fmt_num(used),
                pool = fmt_num(pool)
            )
        } else {
            format!(
                "{kv_type} · {used} of {pool} positions ({percent}%)",
                used = fmt_num(used),
                pool = fmt_num(pool)
            )
        };
        Some(match percent {
            0..=69 => format!("{} {text}", colors.colorize("green", MARKER_OK)),
            70..=89 => format!("{} {text}", colors.colorize("yellow", MARKER_WARN)),
            _ => format!("{} {text}", colors.colorize("red", MARKER_WARN))
        })
    }

    /// The cache folder on disk: what it holds against its bound, and how
    /// often a request picked up from it.
    ///
    /// The line comes only when the server reports the disk tier on. The
    /// figures are the server's own counters, so a folder it does not write
    /// and a build that answers no such counter name nothing here.
    pub(super) fn cache_disk_line(&self) -> Option<String> {
        if self.metrics.cache_disk_enabled != Some(true) {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if let Some(bytes) = self.metrics.cache_disk_bytes {
            let bound = match self.metrics.cache_disk_budget_bytes {
                Some(0) => " · unbounded".to_string(),
                Some(budget) => format!(" of {}", gib_of(budget)),
                None => String::new()
            };
            parts.push(format!("{}{bound}", gib_of(bytes)));
        }
        if let Some(hits) = self.metrics.cache_disk_hits_total {
            parts.push(format!("{hits} restored from disk"));
        }
        Some(if parts.is_empty() {
            "on".to_string()
        } else {
            parts.join(" · ")
        })
    }

    /// The engine parameters the next start would change, with the warning
    /// mark: for each parameter that runs differently now than it would run
    /// at the next start, the running value beside the value the settings
    /// pin. A parameter the settings leave unset, or one that matches, names
    /// nothing here.
    pub(super) fn param_drift_line(&self, colors: &ColorScheme) -> Option<String> {
        let drifted = [
            ("Context", self.param_drift.context),
            ("Chats", self.param_drift.slots),
            ("KV pool", self.param_drift.kv_pool_positions)
        ]
        .into_iter()
        .filter(|(_, drift)| drift.drift)
        .map(|(label, drift)| {
            format!(
                "{label} {} → {}",
                fmt_num(drift.running.unwrap_or_default()),
                fmt_num(drift.next_start.unwrap_or_default())
            )
        })
        .collect::<Vec<_>>();
        if drifted.is_empty() {
            return None;
        }
        Some(format!(
            "{} {} — restart to apply: xenon model restart",
            colors.colorize("yellow", MARKER_WARN),
            drifted.join(" · ")
        ))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::status::output::compare_param;

    #[test]
    fn a_drifted_parameter_names_the_running_and_next_values() {
        let mut output = StatusOutput::idle(8731);
        output.param_drift.context = compare_param(Some(262_144), Some(131_072));
        let line = output
            .param_drift_line(&ColorScheme::plain())
            .expect("the drift line");
        assert!(line.contains(MARKER_WARN), "{line}");
        assert!(line.contains("Context 262,144 → 131,072"), "{line}");
        assert!(line.contains("xenon model restart"), "{line}");
    }

    #[test]
    fn a_setting_that_matches_or_is_unset_names_no_drift_line() {
        let mut output = StatusOutput::idle(8731);
        output.param_drift.context = compare_param(Some(262_144), Some(262_144));
        output.param_drift.slots = compare_param(Some(8), None);
        assert_eq!(output.param_drift_line(&ColorScheme::plain()), None);
    }

    #[test]
    fn a_loom_program_line_names_the_programs_own_pool() {
        let mut output = StatusOutput::idle(8731);
        output.kv_cache_type = Some("loom".to_string());
        output.kv_pool_positions = Some(262_144);
        output.metrics.kv_used_positions = Some(131_072);
        let line = output
            .kv_cache_line(&ColorScheme::plain())
            .expect("the KV line");
        assert!(line.contains("loom · program pool"), "{line}");
        assert!(
            line.contains("131,072 of 262,144 positions (50%)"),
            "{line}"
        );
    }

    #[test]
    fn a_loom_program_line_names_the_pool_without_a_fill() {
        let mut output = StatusOutput::idle(8731);
        output.kv_cache_type = Some("loom".to_string());
        output.kv_pool_positions = Some(262_144);
        let line = output
            .kv_cache_line(&ColorScheme::plain())
            .expect("the KV line");
        assert!(
            line.contains("loom · program pool 262,144 positions"),
            "{line}"
        );
    }

    #[test]
    fn a_checkpoint_line_keeps_its_plain_pool_wording() {
        let mut output = StatusOutput::idle(8731);
        output.kv_cache_type = Some("bf16".to_string());
        output.kv_pool_positions = Some(262_144);
        output.metrics.kv_used_positions = Some(131_072);
        let line = output
            .kv_cache_line(&ColorScheme::plain())
            .expect("the KV line");
        assert!(
            line.contains("bf16 · 131,072 of 262,144 positions (50%)"),
            "{line}"
        );
        assert!(!line.contains("program pool"), "{line}");
    }

    #[test]
    fn a_disk_tier_line_names_what_the_folder_holds_and_its_bound() {
        let mut output = StatusOutput::idle(8731);
        output.metrics.cache_disk_enabled = Some(true);
        output.metrics.cache_disk_bytes = Some(32 * 1024 * 1024 * 1024);
        output.metrics.cache_disk_budget_bytes = Some(64 * 1024 * 1024 * 1024);
        output.metrics.cache_disk_hits_total = Some(12);
        let line = output.cache_disk_line().expect("the disk line");
        assert_eq!(line, "32 GiB of 64 GiB · 12 restored from disk", "{line}");
    }

    #[test]
    fn an_unbounded_folder_names_no_bound() {
        let mut output = StatusOutput::idle(8731);
        output.metrics.cache_disk_enabled = Some(true);
        output.metrics.cache_disk_bytes = Some(1024 * 1024);
        output.metrics.cache_disk_budget_bytes = Some(0);
        assert_eq!(
            output.cache_disk_line().as_deref(),
            Some("1 MiB · unbounded")
        );
    }

    #[test]
    fn a_disk_tier_the_server_reports_off_names_no_line() {
        let mut output = StatusOutput::idle(8731);
        output.metrics.cache_disk_enabled = Some(false);
        output.metrics.cache_disk_bytes = Some(1024);
        assert_eq!(output.cache_disk_line(), None);
        output.metrics.cache_disk_enabled = None;
        assert_eq!(output.cache_disk_line(), None);
    }

    #[test]
    fn a_tier_on_without_figures_still_names_it_on() {
        let mut output = StatusOutput::idle(8731);
        output.metrics.cache_disk_enabled = Some(true);
        assert_eq!(output.cache_disk_line().as_deref(), Some("on"));
    }

    #[test]
    fn a_checkpoint_line_without_a_fill_keeps_its_plain_pool_wording() {
        let mut output = StatusOutput::idle(8731);
        output.kv_cache_type = Some("bf16".to_string());
        output.kv_pool_positions = Some(262_144);
        let line = output
            .kv_cache_line(&ColorScheme::plain())
            .expect("the KV line");
        assert!(line.contains("bf16 · pool 262,144 positions"), "{line}");
        assert!(!line.contains("program pool"), "{line}");
    }
}
