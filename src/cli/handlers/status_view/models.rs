// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The models table: every model the server serves — the state it is in,
//! the memory it takes, and the command that stops the ones that are up.

use comfy_table::{Cell, Color};

use crate::{
    cli::output::{ColorScheme, header_cells, styled_table},
    server::status::output::{ModelRowState, StatusOutput},
    weights::gibibytes_f64
};

/// The size cell of a models row: the gibibytes, or a dash when unknown.
fn size_cell(gib: Option<f64>) -> Cell {
    gib.map_or_else(
        || Cell::new("—").fg(Color::DarkGrey),
        |gib| Cell::new(format!("{gib:.1} GiB")).fg(Color::Green)
    )
}

impl StatusOutput {
    /// Print every model the server serves: the state each is in — the
    /// main model answers, a resident model sits in memory, the rest load
    /// on their first request — the memory each takes, and the command
    /// that stops the ones that are up.
    pub(super) fn print_models(&self, colors: &ColorScheme) {
        let rows = self.model_rows();
        if rows.is_empty() {
            return;
        }
        let mut table = styled_table();
        table.set_header(header_cells(&["MODEL", "STATE", "MEMORY", "STOP"]));
        for row in rows {
            let (state, color) = match row.state {
                ModelRowState::Ready => ("ready · answers", Color::Green),
                ModelRowState::Resident => ("resident", Color::Green),
                ModelRowState::OnRequest => ("loads on request", Color::DarkGrey)
            };
            let model_cell = match &row.source {
                Some(source) => format!("{}\n{}", row.label, source),
                None => row.label.clone()
            };
            table.add_row(vec![
                Cell::new(model_cell).fg(Color::White),
                Cell::new(state).fg(color),
                size_cell(row.memory_bytes.map(gibibytes_f64)),
                Cell::new(row.stop_command).fg(Color::DarkGrey),
            ]);
        }
        println!(
            "\n{}\n{table}",
            colors.colorize("light_blue", "Models — what the server serves")
        );
    }
}
