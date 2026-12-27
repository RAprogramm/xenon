// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Printing the status: the CLI section, the server report, the models rows
//! and the next step.

use crate::{
    cli::output::{ColorScheme, MARKER_WARN},
    dev::install::{installed_path, staleness},
    server::status::output::StatusOutput
};

mod metrics;
mod models;
mod next_step;
mod report;

/// Print the line about the CLI itself: the version, whether it is current,
/// and where the binary lives.
pub fn print_cli(colors: &ColorScheme) {
    let head = colors.colorize("bold", &format!("xenon {}", env!("CARGO_PKG_VERSION")));
    let install = installed_path().display().to_string();
    match staleness() {
        None => println!("{head} · up to date · {install}"),
        Some(reason) => println!(
            "{} {head} · {reason} · {install}",
            colors.colorize("yellow", MARKER_WARN)
        )
    }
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
