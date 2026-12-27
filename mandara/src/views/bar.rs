// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The bar item: the decode speed of the window that just ran beside the
//! chats it serves while the server serves, its icon otherwise.

use num_traits::ToPrimitive;

use super::{ICON_PX, TIGHT_GAP};
use crate::{
    files::Status,
    format::{active, activity_caption},
    mandara::plugin::{types::Tone, ui},
    state::State,
    tree::Tree
};

/// The icon every bar state carries, and the label beside it.
const IDLE_ICON: &str = "zap";

/// The bar item.
pub fn bar(s: &State) -> ui::View {
    let mut t = Tree::default();
    let (text, tone, icon) = s.status.as_ref().map_or_else(
        || ("no data".to_string(), Tone::Muted, IDLE_ICON),
        bar_label
    );
    let hint = s.status.as_ref().map_or_else(
        || "Xenon — waiting for the status files".to_string(),
        |status| {
            if !status.running() {
                "Xenon — the server is not running".to_string()
            } else if active(status) {
                format!("Xenon — {}", activity_caption(status))
            } else {
                format!("Xenon — {}", status.get("MODEL"))
            }
        }
    );
    let label = t.text(&text, 0.0);
    t.tone(label, tone);
    t.node(label).hint = hint;
    let glyph = t.icon(icon, ICON_PX);
    t.tone(glyph, tone);
    let root = t.row(TIGHT_GAP, &[glyph, label]);
    t.view(root, "")
}

/// The bar label of a server status: the speed of the window that just ran
/// beside the chats it serves while the server serves, the activity word
/// while the window holds no gain, a quiet icon while it idles, and an
/// error icon while it is down.
fn bar_label(status: &Status) -> (String, Tone, &'static str) {
    if !status.running() {
        return (String::new(), Tone::Error, "server");
    }
    if !active(status) {
        return (String::new(), Tone::Muted, IDLE_ICON);
    }
    let decode = status.number("DECODE_TOK_S");
    if decode > 0.0 {
        let chats = status.number("IN_FLIGHT").to_u32().unwrap_or(0);
        return (
            format!("{decode:.0} t/s · {chats}"),
            Tone::Success,
            IDLE_ICON
        );
    }
    ("working".to_string(), Tone::Success, IDLE_ICON)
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
    fn the_bar_shows_the_window_speed_beside_the_chats() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("IN_FLIGHT", "2"),
            ("DECODE_TOK_S", "86.4")
        ]);
        assert_eq!(
            bar_label(&status),
            ("86 t/s · 2".to_string(), Tone::Success, "zap")
        );
    }

    #[test]
    fn the_bar_shows_working_while_the_window_holds_no_gain() {
        let status = status_with(&[("RUNNING", "1"), ("IN_FLIGHT", "1"), ("DECODE_TOK_S", "0")]);
        assert_eq!(
            bar_label(&status),
            ("working".to_string(), Tone::Success, "zap")
        );
    }

    #[test]
    fn the_bar_shows_only_a_quiet_icon_while_the_server_waits() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("IN_FLIGHT", "0"),
            ("DECODE_TOK_S", "114.3")
        ]);
        assert_eq!(bar_label(&status), (String::new(), Tone::Muted, "zap"));
    }

    #[test]
    fn the_bar_shows_an_error_icon_while_the_server_is_down() {
        let status = status_with(&[("RUNNING", "0")]);
        assert_eq!(bar_label(&status), (String::new(), Tone::Error, "server"));
    }

    #[test]
    fn every_bar_state_carries_an_icon() {
        for pairs in [
            vec![("RUNNING", "1"), ("IN_FLIGHT", "1"), ("DECODE_TOK_S", "1")],
            vec![("RUNNING", "1"), ("IN_FLIGHT", "0")],
            vec![("RUNNING", "0")],
            vec![]
        ] {
            let status = status_with(&pairs);
            assert_ne!(bar_label(&status).2, "");
        }
    }
}
