// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Printing the status: the CLI section, the server report, the models rows
//! and the next step.

use crate::{
    cli::output::{ColorScheme, MARKER_OK, MARKER_WARN, field},
    dev::install::{installed_path, staleness},
    server::status::output::StatusOutput
};

mod models;
mod next_step;
mod report;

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
    field("Install", &format!("{mark} {value}"));
}

impl StatusOutput {
    /// Print the report.
    ///
    /// # Arguments
    ///
    /// * `colors` — the colour scheme the terminal uses.
    /// * `detailed` — whether to include the raw token and sidecar counters.
    pub fn print(&self, colors: &ColorScheme, detailed: bool) {
        let rows = self.model_rows();
        self.print_table(colors, detailed, &rows);
        models::print_models(colors, &rows);
        self.print_next_step();
    }
}
