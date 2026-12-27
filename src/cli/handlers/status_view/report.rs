// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The server report: the headline that carries the state, the version and
//! the port, then the flat list of fields — the model, the NPU models, the
//! context, the chats, the KV cache, the update and the search rows.

use crate::{
    cli::output::{ColorScheme, MARKER_OK, MARKER_WARN, field, fmt_count, fmt_num},
    server::{
        metrics::trend,
        status::{
            output::{ModelRow, ModelRowState, SearchStatus, StatusOutput},
            text::update_checked_text
        }
    },
    weights::gibibytes_f64
};

/// The main model line: its label, the state it is in, and the memory it
/// takes.
///
/// The ready row is the model the server answers with; a server that serves
/// the NPU models alone carries no ready row, and no line comes back.
fn model_field(rows: &[ModelRow]) -> Option<String> {
    let row = rows
        .iter()
        .find(|row| row.state == ModelRowState::Ready)?;
    let memory = row
        .memory_bytes
        .map_or_else(String::new, |bytes| format!(" · {:.1} GiB", gibibytes_f64(bytes)));
    Some(format!("{} · ready{memory}", row.label))
}

impl StatusOutput {
    /// Print the server report: the headline, then the flat list of fields.
    pub(super) fn print_table(&self, colors: &ColorScheme, detailed: bool, rows: &[ModelRow]) {
        println!(
            "{}  {}",
            colors.colorize("bold", "Halogen"),
            self.headline(colors)
        );
        if self.is_running() {
            if let Some(text) = model_field(rows) {
                field("Model", &text);
            }
            if let Some(text) = self.npu_line() {
                field("NPU", &text);
            }
            if let Some(text) = self.context_line() {
                field("Context", &text);
            }
            if let Some(text) = self.chats_line(colors) {
                field("Chats", &text);
            }
            if let Some(text) = self.kv_cache_line(colors) {
                field("KV cache", &text);
            }
            if detailed {
                if let Some(text) = self.decode_line(colors) {
                    field("Decode", &text);
                }
                if let Some(text) = self.served_line(colors) {
                    field("Served", &text);
                }
                self.push_detailed_fields();
            }
            field("Web search", &self.search_line(colors));
        }
        field("Update", &self.update_line(colors));
    }

    /// The state of the server itself, with its status symbol.
    ///
    /// The state tells the truth of the moment: a server that does not run
    /// says so, and one that runs without a model carries the warning mark.
    /// Only a server that answers with a model, or that serves the NPU
    /// models, carries the green mark.
    fn server_state(&self, colors: &ColorScheme) -> String {
        if self.version.is_none() && !self.is_running() {
            return colors.colorize(
                "yellow",
                &format!("{MARKER_WARN} not installed — run `xenon init`")
            );
        }
        if self.is_running() {
            let serving = self.model.is_some() || !self.npu_sidecars.is_empty();
            let marker = if serving {
                colors.colorize("green", MARKER_OK)
            } else {
                colors.colorize("yellow", MARKER_WARN)
            };
            return format!("{marker} {}", self.container_status);
        }
        colors.colorize("yellow", &format!("{MARKER_WARN} not running"))
    }

    /// The headline of the block: the state, the version the image carries,
    /// and the port the server answers on — one line.
    fn headline(&self, colors: &ColorScheme) -> String {
        let state = self.server_state(colors);
        if self.version.is_none() && !self.is_running() {
            return state;
        }
        let version = self
            .version
            .as_deref()
            .map_or_else(String::new, |version| format!(" — v{version}"));
        let tail = format!("{version} · port {}", self.port);
        let shade = if self.is_running() { "green" } else { "dim" };
        format!("{state}{}", colors.colorize(shade, &tail))
    }

    /// The NPU models the engine serves: how many it holds in memory and how
    /// many it loads on the first request.
    fn npu_line(&self) -> Option<String> {
        if self.npu_sidecars.is_empty() && self.npu_served.is_empty() {
            return None;
        }
        let resident = self.npu_sidecars.len();
        let on_request = self
            .npu_served
            .iter()
            .filter(|id| !self.npu_sidecars.contains(id))
            .count();
        Some(format!("{resident} resident · {on_request} on request"))
    }

    /// The context the engine was started with.
    fn context_line(&self) -> Option<String> {
        let ctx = self.context?;
        let vision = self.vision.map_or_else(String::new, |on| {
            format!(" · vision {}", if on { "on" } else { "off" })
        });
        Some(format!("{} tokens{vision}", fmt_num(ctx)))
    }

    /// The chats the engine serves right now, with the state symbol.
    fn chats_line(&self, colors: &ColorScheme) -> Option<String> {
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
    fn decode_line(&self, colors: &ColorScheme) -> Option<String> {
        let tok_s = self.metrics.decode_tok_s?;
        let mut text = format!("{tok_s:.1} tok/s average");
        if let Some(trend) = trend(self) {
            text.push_str(" · ");
            text.push_str(&trend);
        }
        Some(format!("{} {text}", colors.colorize("green", MARKER_OK)))
    }

    /// The prompt and generated counters with the prefill speed.
    fn served_line(&self, colors: &ColorScheme) -> Option<String> {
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
    fn kv_cache_line(&self, colors: &ColorScheme) -> Option<String> {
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
    fn push_detailed_fields(&self) {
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

    /// The state of the engine image against the upstream registry, with the
    /// time of the last check.
    fn update_line(&self, colors: &ColorScheme) -> String {
        let checked = update_checked_text();
        self.update_hint.as_ref().map_or_else(
            || {
                format!(
                    "{} up to date · {checked}",
                    colors.colorize("green", MARKER_OK)
                )
            },
            |hint| {
                format!(
                    "{} {hint} · {checked}",
                    colors.colorize("yellow", MARKER_WARN)
                )
            }
        )
    }

    /// The state of the local web search service, with the state symbol.
    fn search_line(&self, colors: &ColorScheme) -> String {
        match self.search_status {
            SearchStatus::Running => format!(
                "{} on — the local service answers",
                colors.colorize("green", MARKER_OK)
            ),
            SearchStatus::Unreachable => format!(
                "{} running but not answering",
                colors.colorize("yellow", MARKER_WARN)
            ),
            SearchStatus::Stopped => format!(
                "{} off — stopped. Start it: xenon search start",
                colors.colorize("yellow", MARKER_WARN)
            ),
            SearchStatus::NotSetup => format!(
                "{} off — not set up: xenon search install",
                colors.colorize("yellow", MARKER_WARN)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        cli::output::{ColorScheme, MARKER_OK, MARKER_WARN},
        registry::models::ModelKey,
        server::status::output::StatusOutput
    };

    #[test]
    fn a_container_that_vanished_is_not_running() {
        let mut output = StatusOutput::idle(8731);
        output.container_status = String::new();
        assert!(!output.is_running());
        output.container_status = "not running".to_string();
        assert!(!output.is_running());
        output.container_status = "Up 3 hours".to_string();
        assert!(output.is_running());
    }

    #[test]
    fn a_stopped_server_says_it_is_not_running() {
        let mut output = StatusOutput::idle(8731);
        output.version = Some("0.23.5".to_string());
        output.container_status = "not running".to_string();
        let state = output.server_state(&ColorScheme::plain());
        assert!(state.contains("not running"));
        assert!(!state.contains("ready"));
    }

    #[test]
    fn a_machine_without_the_server_names_init() {
        let output = StatusOutput::idle(8731);
        let state = output.server_state(&ColorScheme::plain());
        assert!(state.contains("not installed"));
    }

    #[test]
    fn a_running_server_without_a_model_carries_the_warning_mark() {
        let mut output = StatusOutput::idle(8731);
        output.version = Some("0.23.5".to_string());
        output.container_status = "running without a model (Up 3 hours)".to_string();
        let state = output.server_state(&ColorScheme::plain());
        assert!(state.contains("running without a model"));
        assert!(state.contains(MARKER_WARN));
        assert!(!state.contains(MARKER_OK));
    }

    #[test]
    fn a_running_server_with_a_model_carries_the_ok_mark() {
        let mut output = StatusOutput::idle(8731);
        output.version = Some("0.23.5".to_string());
        output.container_status = "Up 3 hours".to_string();
        output.model = Some(ModelKey::Qwen4_35B);
        let state = output.server_state(&ColorScheme::plain());
        assert!(state.contains("Up 3 hours"));
        assert!(state.contains(MARKER_OK));
        assert!(!state.contains(MARKER_WARN));
    }

    #[test]
    fn an_npu_only_server_keeps_the_ok_mark() {
        let mut output = StatusOutput::idle(8731);
        output.version = Some("0.23.5".to_string());
        output.model = Some(ModelKey::Qwen4_35B);
        output.container_status = "NPU-only (Up 3 hours)".to_string();
        output.npu_sidecars = vec!["flux2-klein-4b".to_string()];
        let state = output.server_state(&ColorScheme::plain());
        assert!(state.contains("NPU-only"));
        assert!(state.contains(MARKER_OK));
        assert!(!state.contains(MARKER_WARN));
    }
}
