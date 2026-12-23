// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The bar item: the decode speed of the window that just ran while the
//! server serves, its state otherwise.

use super::TIGHT_GAP;
use crate::{
    files::Status,
    format::{active, activity_caption},
    mandara::plugin::{types::Tone, ui},
    state::State,
    tree::Tree
};

/// The bar item.
pub fn bar(s: &State) -> ui::View {
    let mut t = Tree::default();
    let (text, tone, hint) = match &s.status {
        Some(status) if status.running() => {
            let text = running_label(status);
            let hint = if active(status) {
                format!("Xenon — {}", activity_caption(status))
            } else {
                format!("Xenon — {}", status.get("MODEL"))
            };
            (text, Tone::Success, hint)
        }
        Some(_) => (
            "down".to_string(),
            Tone::Error,
            "Xenon — the server is not running".to_string()
        ),
        None => (
            "no data".to_string(),
            Tone::Muted,
            "Xenon — waiting for the status files".to_string()
        )
    };
    let label = t.text(&text, 0.0);
    t.tone(label, tone);
    t.node(label).hint = hint;
    let root = t.row(TIGHT_GAP, &[label]);
    t.view(root, "")
}

/// The bar label while the server runs: the speed of the window that just
/// ran once it serves, the activity word while the window holds no gain,
/// and `idle` while it waits.
fn running_label(status: &Status) -> String {
    if !active(status) {
        return "idle".to_string();
    }
    let decode = status.number("DECODE_TOK_S");
    if decode > 0.0 {
        format!("{decode:.0} tok/s")
    } else {
        "working".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status_with(pairs: &[(&str, &str)]) -> Status {
        let text = pairs
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join("\n");
        Status::parse(&text)
    }

    #[test]
    fn the_bar_shows_the_window_speed_while_it_serves() {
        let status = status_with(&[("IN_FLIGHT", "1"), ("DECODE_TOK_S", "114.3")]);
        assert_eq!(running_label(&status), "114 tok/s");
    }

    #[test]
    fn the_bar_shows_working_while_the_window_holds_no_gain() {
        let status = status_with(&[("IN_FLIGHT", "1"), ("DECODE_TOK_S", "0")]);
        assert_eq!(running_label(&status), "working");
    }

    #[test]
    fn the_bar_shows_idle_while_the_server_waits() {
        let status = status_with(&[("IN_FLIGHT", "0"), ("DECODE_TOK_S", "114.3")]);
        assert_eq!(running_label(&status), "idle");
    }
}
