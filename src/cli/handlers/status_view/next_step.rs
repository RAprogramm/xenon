// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The next step: the line that tells the user what to do after the report.

use std::io::{Write, stdout};

use crate::{
    cli::output::hint,
    registry::models::ModelKey,
    server::{
        setup_running,
        status::{output::StatusOutput, report::config_exists}
    }
};

impl StatusOutput {
    /// The next step of a server that runs: what to load, or how to leave it
    /// once it serves a model.
    #[must_use]
    pub(super) fn running_next_steps(&self) -> Vec<&'static str> {
        if self.container_status.contains("NPU-only") {
            return vec!["Next: load the big model — `xenon model use <model>`"];
        }
        if self.model.is_none() {
            return vec![
                "Next: load a model — `xenon model use <model>`",
                "Or serve the NPU models alone — `xenon model npu serve`",
            ];
        }
        vec!["Next: watch the log — `xenon log`, or stop the server — `xenon stop`"]
    }

    /// The line that tells the user what to do next.
    ///
    /// A line follows the separator on every path, so the report never closes
    /// on a blank line.
    pub(super) fn print_next_step(&self) {
        if !self.is_running() {
            println!();
            if setup_running() {
                let _ = stdout()
                    .lock()
                    .write_all(b"The setup runs right now. Watch it: `xenon status`\n");
                return;
            }
            if !config_exists() {
                println!(
                    "This machine is not set up yet. Run `xenon init` to fetch the server and {}.",
                    ModelKey::Qwen.display_label()
                );
                return;
            }
            match self.last_used {
                Some(last) => hint(&format!(
                    "Next: start the server with the last used model ({last}) — `xenon start`"
                )),
                None => hint(
                    "Next: start the server — `xenon start`, then load a model — \
                     `xenon model use <model>`"
                )
            }
            return;
        }
        let steps = self.running_next_steps();
        println!();
        for step in steps {
            hint(step);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::server::status::output::StatusOutput;

    #[test]
    fn a_server_that_serves_a_model_ends_on_a_real_step() {
        let mut output = StatusOutput::idle(8731);
        output.container_status = "Up 3 hours".to_string();
        output.model = Some(crate::registry::models::ModelKey::Qwen4_35B);
        let steps = output.running_next_steps();
        assert_eq!(steps.len(), 1);
        assert!(steps[0].starts_with("Next: "));
        assert!(steps[0].contains("`xenon log`"));
        assert!(steps[0].contains("`xenon stop`"));
    }

    #[test]
    fn a_running_report_always_has_a_line_after_the_separator() {
        let mut output = StatusOutput::idle(8731);
        output.container_status = "NPU-only (Up 3 hours)".to_string();
        assert_eq!(output.running_next_steps().len(), 1);
        output.container_status = "Up 3 hours".to_string();
        output.model = None;
        assert_eq!(output.running_next_steps().len(), 2);
    }
}
