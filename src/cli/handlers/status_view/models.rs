// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The models table: every model the server serves — the state it is in,
//! the memory it takes, and the command that stops the ones that are up.

use comfy_table::{Cell, Color};

use crate::{
    cli::output::{ColorScheme, header_cells, styled_table},
    server::status::output::{ModelRow, ModelRowState, RowMemory},
    weights::gibibytes_f64
};

/// The size cell of a models row: the gibibytes, `n/a` when the read of
/// the memory failed, or a dash when no size is known.
fn size_cell(memory: &RowMemory) -> Cell {
    match memory {
        RowMemory::Bytes(bytes) => {
            Cell::new(format!("{:.1} GiB", gibibytes_f64(*bytes))).fg(Color::Green)
        }
        RowMemory::Unreadable => Cell::new("n/a").fg(Color::Yellow),
        RowMemory::Unknown => Cell::new("—").fg(Color::DarkGrey)
    }
}

/// Print every model the server serves: the state each is in, the memory it
/// takes, and the command that stops the ones that are up.
///
/// # Arguments
///
/// * `colors` — the colors of the terminal.
/// * `rows` — the rows the server report already built.
pub(super) fn print_models(colors: &ColorScheme, rows: &[ModelRow]) {
    if rows.is_empty() {
        return;
    }
    let mut table = styled_table();
    table.set_header(header_cells(&["MODEL", "STATE", "MEMORY", "STOP"]));
    for row in rows {
        let (state, color) = match row.state {
            ModelRowState::Ready => ("ready", Color::Green),
            ModelRowState::Resident => ("resident", Color::Green),
            ModelRowState::OnRequest => ("on request", Color::DarkGrey)
        };
        table.add_row(vec![
            Cell::new(&row.label).fg(Color::White),
            Cell::new(state).fg(color),
            size_cell(&row.memory),
            Cell::new(&row.stop_command).fg(Color::DarkGrey),
        ]);
    }
    println!(
        "\n{}\n{table}",
        colors.colorize("light_blue", "Models — what the server serves")
    );
}

#[cfg(test)]
mod tests {
    use super::size_cell;
    use crate::server::status::output::RowMemory;

    #[test]
    fn a_failed_read_is_not_a_dash() {
        let cell = size_cell(&RowMemory::Unreadable);
        assert_ne!(cell.content(), "—");
        assert_eq!(cell.content(), "n/a");
    }

    #[test]
    fn a_known_size_shows_its_gibibytes() {
        let cell = size_cell(&RowMemory::Bytes(45 * 1_073_741_824));
        assert_eq!(cell.content(), "45.0 GiB");
    }
}
