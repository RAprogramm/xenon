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
    /// The line that tells the user what to do next.
    pub(super) fn print_next_step(&self) {
        println!();
        if !self.is_running() {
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
        if self.container_status.contains("NPU-only") {
            hint("Next: load the big model — `xenon model use <model>`");
            return;
        }
        if self.model.is_none() {
            hint("Next: load a model — `xenon model use <model>`");
            hint("Or serve the NPU models alone — `xenon model npu serve`");
        }
    }
}
