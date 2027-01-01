// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The server report: the headline that carries the state, the version and
//! the port, then the fields that name the machine — the model, the NPU
//! models, the update and the search rows. The engine metrics live in
//! [`super::metrics`].

use crate::{
    cli::output::{ColorScheme, MARKER_OK, MARKER_WARN, field},
    registry::upstream::EngineUpdate,
    server::status::{
        output::{ModelRow, ModelRowState, RowMemory, SearchStatus, StatusOutput},
        text::update_checked_text
    },
    weights::gibibytes_f64
};

/// The main model line: its label, the state it is in, and the memory it
/// takes — `n/a` when the read of the memory failed.
///
/// The ready row is the model the server answers with; a server that serves
/// the NPU models alone carries no ready row, and no line comes back.
fn model_field(rows: &[ModelRow]) -> Option<String> {
    let row = rows.iter().find(|row| row.state == ModelRowState::Ready)?;
    let memory = match row.memory {
        RowMemory::Bytes(bytes) => format!(" · {:.1} GiB", gibibytes_f64(bytes)),
        RowMemory::Unreadable => " · n/a".to_string(),
        RowMemory::Unknown => String::new()
    };
    Some(format!("{} · ready{memory}", row.label))
}

/// The name the status report gives the server program at the head of the
/// block. The style guide forbids the bare name "Halogen" in user text.
const SERVER_NAME: &str = "Halogen Flash";

impl StatusOutput {
    /// Print the server report: the headline, then the flat list of fields.
    pub(super) fn print_table(&self, colors: &ColorScheme, detailed: bool, rows: &[ModelRow]) {
        println!(
            "{}  {}",
            colors.colorize("bold", SERVER_NAME),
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
            if let Some(text) = self.cache_disk_line() {
                field("Cache disk", &text);
            }
            if let Some(text) = self.param_drift_line(colors) {
                field("Params", &text);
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
        if let Some(text) = self.program_line() {
            field("Program", &text);
        }
        if let Some(text) = self.refusals_line() {
            field("Refusals", &text);
        }
        field("Update", &self.update_line(colors));
    }

    /// The Loom program the checkpoint names: the kind the package's own
    /// manifest carries, which is also the kind the routes answer.
    fn program_line(&self) -> Option<String> {
        self.loom_kind
            .map(|kind| format!("Loom {} program", kind.as_str()))
    }

    /// The request fields the configured package refuses, by name.
    fn refusals_line(&self) -> Option<String> {
        self.loom_refusals.as_ref().map(|fields| {
            fields
                .iter()
                .map(crate::weights::RefusedField::as_str)
                .collect::<Vec<_>>()
                .join(" · ")
        })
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

    /// The state of the engine image against the upstream registry, with the
    /// time of the last check.
    fn update_line(&self, colors: &ColorScheme) -> String {
        let checked = update_checked_text();
        match self.update_hint.as_ref() {
            Some(EngineUpdate::Available(hint)) => format!(
                "{} {hint} · {checked}",
                colors.colorize("yellow", MARKER_WARN)
            ),
            Some(EngineUpdate::Ahead(text)) => {
                format!("{} {text} · {checked}", colors.colorize("green", MARKER_OK))
            }
            _ => format!(
                "{} up to date · {checked}",
                colors.colorize("green", MARKER_OK)
            )
        }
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
    use super::SERVER_NAME;
    use crate::{
        cli::output::{ColorScheme, MARKER_OK, MARKER_WARN},
        registry::models::ModelKey,
        server::status::output::StatusOutput,
        weights::PackageKind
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

    #[test]
    fn the_headline_names_the_server_halogen_flash() {
        let mut output = StatusOutput::idle(8731);
        output.version = Some("0.27.1".to_string());
        output.container_status = "Up 40 minutes".to_string();
        let line = format!("{SERVER_NAME}  {}", output.headline(&ColorScheme::plain()));
        assert!(line.starts_with("Halogen Flash  "));
        assert!(line.contains("Up 40 minutes"));
        assert!(line.contains("v0.27.1"));
        assert!(line.contains("port 8731"));
    }

    #[test]
    fn the_program_line_names_the_kind_of_the_configured_package() {
        let mut output = StatusOutput::idle(8731);
        output.loom_kind = Some(PackageKind::Speech);
        assert_eq!(
            output.program_line().as_deref(),
            Some("Loom speech program")
        );
        output.loom_kind = Some(PackageKind::Recognition);
        assert_eq!(
            output.program_line().as_deref(),
            Some("Loom recognition program")
        );
    }

    #[test]
    fn a_checkpoint_without_a_package_names_no_program() {
        let output = StatusOutput::idle(8731);
        assert_eq!(output.program_line(), None);
        assert_eq!(output.refusals_line(), None);
    }

    #[test]
    fn the_refusals_line_names_the_refused_fields_in_order() {
        let mut output = StatusOutput::idle(8731);
        output.loom_refusals = Some(vec![
            crate::weights::RefusedField::Tools,
            crate::weights::RefusedField::ReasoningNone,
            crate::weights::RefusedField::Logprobs,
        ]);
        assert_eq!(
            output.refusals_line().as_deref(),
            Some("tools · reasoning none · logprobs, top_logprobs")
        );
    }
}
