// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Printing the status: the table, the models rows and the next step.

use comfy_table::{Cell, Color, ContentArrangement, Table, presets};

use super::{
    output::{ModelRowState, SearchStatus, StatusOutput},
    report::config_exists,
    text::update_checked_text
};
use crate::{
    cli::output::{ColorScheme, MARKER_OK, MARKER_WARN, field, fmt_count, fmt_num},
    dev::install::{installed_path, staleness},
    registry::models::ModelKey,
    server::setup_running
};

/// Print the section about the CLI itself: the version and the install.
pub fn print_cli(colors: &ColorScheme) {
    println!(
        "{}",
        colors.colorize("bold", &format!("xenon {}", env!("CARGO_PKG_VERSION")))
    );
    let install = installed_path().display().to_string();
    let stale = staleness();
    let mark = if stale.is_none() {
        colors.colorize("green", MARKER_OK)
    } else {
        colors.colorize("yellow", MARKER_WARN)
    };
    let value = stale.map_or_else(
        || format!("{install} · up to date"),
        |reason| format!("{install} · {reason}")
    );
    crate::cli::output::field("Install", &format!("{mark} {value}"));
}
/// The size cell of a models row: the gibibytes, or a dash when unknown.
fn size_cell(gib: Option<f64>) -> Cell {
    gib.map_or_else(
        || Cell::new("—").fg(Color::DarkGrey),
        |gib| Cell::new(format!("{gib:.1} GiB")).fg(Color::Green)
    )
}

impl StatusOutput {
    /// Print the report.
    ///
    /// # Arguments
    ///
    /// * `colors` — the colour scheme the terminal uses.
    /// * `detailed` — whether to include the raw token and sidecar counters.
    pub fn print(&self, colors: &ColorScheme, detailed: bool) {
        self.print_table(colors, detailed);
        self.print_models(colors);
        self.print_next_step();
    }

    /// Whether the server container runs at all.
    ///
    /// An empty status means the container was gone by the time its status was
    /// read, which is a server that does not run.
    #[must_use]
    pub fn is_running(&self) -> bool {
        !self.container_status.is_empty() && !self.container_status.starts_with("not running")
    }

    /// Print the server report as a flat list of fields.
    fn print_table(&self, colors: &ColorScheme, detailed: bool) {
        println!(
            "{}  {}",
            colors.colorize("bold", "Server"),
            self.server_state(colors)
        );
        field("Version", &self.version_line(colors));
        if self.is_running() {
            if let Some(text) = self.context_line() {
                field("Context", &text);
            }
            if let Some(text) = self.chats_line(colors) {
                field("Chats", &text);
            }
            if let Some(text) = self.decode_line(colors) {
                field("Decode", &text);
            }
            if let Some(text) = self.served_line(colors) {
                field("Served", &text);
            }
            if let Some(text) = self.kv_cache_line(colors) {
                field("KV cache", &text);
            }
            if detailed {
                self.push_detailed_fields();
            }
        }
        field("Update", &self.update_line(colors));
        field("Web search", &self.search_line(colors));
    }

    /// Print the models that are loaded and ready, the memory each takes,
    /// and the command that stops them.
    fn print_models(&self, colors: &ColorScheme) {
        let rows = self.model_rows();
        if rows.is_empty() {
            return;
        }
        let mut table = Table::new();
        table
            .load_style(presets::UTF8_FULL_CONDENSED)
            .set_content_arrangement(ContentArrangement::Dynamic)
            .set_header(vec![
                Cell::new("MODEL")
                    .fg(Color::Cyan)
                    .add_attribute(comfy_table::Attribute::Bold),
                Cell::new("STATE")
                    .fg(Color::Cyan)
                    .add_attribute(comfy_table::Attribute::Bold),
                Cell::new("MEMORY")
                    .fg(Color::Cyan)
                    .add_attribute(comfy_table::Attribute::Bold),
                Cell::new("STOP")
                    .fg(Color::Cyan)
                    .add_attribute(comfy_table::Attribute::Bold),
            ]);
        for row in rows {
            let state = match row.state {
                ModelRowState::Ready => "ready · answers",
                ModelRowState::Served => "served"
            };
            table.add_row(vec![
                Cell::new(row.label).fg(Color::White),
                Cell::new(state).fg(Color::Green),
                size_cell(row.memory_bytes.map(crate::weights::gibibytes_f64)),
                Cell::new(row.stop_command).fg(Color::DarkGrey),
            ]);
        }
        println!(
            "\n{}\n{table}",
            colors.colorize("light_blue", "Models — loaded and ready")
        );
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

    /// The engine version and the port it answers on.
    fn version_line(&self, colors: &ColorScheme) -> String {
        let version = self
            .version
            .as_deref()
            .map_or_else(String::new, |version| format!("v{version} · "));
        let text = format!("{version}port {}", self.port);
        if self.is_running() {
            colors.colorize("green", &text)
        } else {
            colors.colorize("dim", &text)
        }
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
        if let Some(trend) = crate::server::metrics::trend(self) {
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
            "{} {} prompt at {:.0} tok/s · {} generated",
            colors.colorize("green", MARKER_OK),
            fmt_count(prompt_total),
            prompt_tok_s,
            fmt_count(gen_total)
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
            "{} · {} of {} positions ({percent}%)",
            kv_type,
            fmt_num(used),
            fmt_num(pool)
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

    /// The line that tells the user what to do next.
    fn print_next_step(&self) {
        println!();
        if !self.is_running() {
            if setup_running() {
                println!("The setup runs right now. Watch it: `xenon status`");
                return;
            }
            if !config_exists() {
                println!(
                    "This machine is not set up yet. Run `xenon init` to fetch the server and {}.",
                    ModelKey::Qwen.label()
                );
                return;
            }
            match self.last_used {
                Some(last) => crate::cli::output::hint(&format!(
                    "Next: start the server with the last used model ({last}) — `xenon start`"
                )),
                None => crate::cli::output::hint(
                    "Next: start the server — `xenon start`, then load a model — \
                     `xenon model use <model>`"
                )
            }
            return;
        }
        if self.container_status.contains("NPU-only") {
            crate::cli::output::hint("Next: load the big model — `xenon model use <model>`");
            return;
        }
        if self.model.is_none() {
            crate::cli::output::hint("Next: load a model — `xenon model use <model>`");
            crate::cli::output::hint("Or serve the NPU models alone — `xenon model npu serve`");
        }
    }
}

/// Collect the warnings the status carries: the outdated binary, the engine
/// update, the nearly full KV cache, and the requirements the machine
/// misses.
///
/// The human report prints them at the top with the fixes; the JSON report
/// carries them as the `warnings` array with the same codes.
///
/// # Arguments
///
/// * `status` — the server status the warnings come from.
/// * `check` — the machine check the unmet requirements come from.
#[cfg(test)]
mod tests {
    use super::*;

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
