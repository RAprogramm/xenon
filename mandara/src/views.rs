// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The views: the shared row helpers and the sizes on Mandara's rhythm,
//! with the three surfaces in their own modules.

pub mod bar;
pub mod desktop;
pub mod log;
pub mod panel;

use crate::{
    files::Status,
    format::{active, ago},
    mandara::plugin::{
        host,
        types::Tone,
        ui::{self, Kind as K}
    },
    state::State,
    tree::Tree
};

/// Spacing and sizes on Mandara's 4 px rhythm.
pub const SECTION_GAP: f32 = 16.0;
pub const ROW_GAP: f32 = 8.0;
pub const TIGHT_GAP: f32 = 4.0;
/// The hero number of the widget, readable from across the room.
pub const HERO_PX: f32 = 28.0;
/// The value size of a tile and of the hero's unit.
pub const VALUE_PX: f32 = 16.0;
pub const TITLE_PX: f32 = 16.0;
pub const CAPTION_PX: f32 = 13.0;
/// The icon of one status row, in px.
pub const ICON_PX: f32 = 16.0;
/// The header icon, beside the title, in px.
pub const HEADER_ICON_PX: f32 = 22.0;
/// The icon of one widget tile, in px.
pub const TILE_ICON_PX: f32 = 14.0;
/// The height the panel body gets, in logical px: the 594 the manifest's
/// `[panel]` height in plugin.toml declares and Mandara 0.66 opens the panel
/// window at once, never resizing it, minus the chrome around the body — the
/// host's 16 px padding on each side, its 8 px gap and 16 px attribution
/// line under the view, and the panel's own header (45), tabs (28), footer
/// (54) and the three 16 px gaps between its rows. The render context's
/// height is the shell's viewport, not this window's, so the body reads the
/// manifest's mirror and the scroll takes what it leaves.
pub const PANEL_BODY_PX: f32 = 363.0;
/// The widest the KV meter of the widget gets.
pub const METER_MAX_PX: f32 = 300.0;
/// The log lines the widget shows while the host sizes it by content.
pub const LOG_LINES_SIZED: usize = 6;
/// The most log lines the panel and the widget show at any height: the
/// panel keeps the window of lines scrollable, the widget caps with the
/// height the host gives it.
pub const LOG_LINES_MAX: usize = 40;
/// The chrome above the log lines of the widget, in px.
pub const LOG_CHROME_PX: f32 = 120.0;
/// The height one log line of the widget takes, in px.
pub const LOG_ENTRY_PX: f32 = 21.0;
/// The characters that fit one log line of the widget.
pub const WIDGET_LOG_CHARS: usize = 44;
/// How old the status may get before the footer says so.
pub const STALE_MS: u64 = 60_000;
/// The most characters one log line of the panel may keep.
pub const LOG_PANEL_CHARS: usize = 50;

/// A settings-list row: an icon, a muted label, then its value at the
/// trailing edge.
pub fn line(t: &mut Tree, icon: &str, label: &str, value: &str) -> u32 {
    let glyph = t.icon(icon, ICON_PX);
    t.tone(glyph, Tone::Muted);
    let label = t.text(label, 0.0);
    t.tone(label, Tone::Muted);
    let spacer = t.add(K::Spacer, "");
    let value = t.text(value, 0.0);
    let row = t.row(ROW_GAP, &[glyph, label, spacer, value]);
    t.grow(row);
    row
}

/// Puts a node at the trailing edge of a column: the column stretches its
/// children across the full width, and a stretched button reads as a wide
/// bar; the spacer pushes the node to the right at its own width.
pub fn trailing(t: &mut Tree, node: u32) -> u32 {
    let spacer = t.add(K::Spacer, "");
    let row = t.row(ROW_GAP, &[spacer, node]);
    t.grow(row);
    row
}

/// One stat tile: an icon beside a muted label, over its bold value.
pub fn tile(t: &mut Tree, icon: &str, label: &str, value: &str) -> u32 {
    let glyph = t.icon(icon, TILE_ICON_PX);
    t.tone(glyph, Tone::Muted);
    let label = t.text(label, CAPTION_PX);
    t.tone(label, Tone::Muted);
    let head = t.row(TIGHT_GAP, &[glyph, label]);
    let value = t.text(value, VALUE_PX);
    t.bold(value);
    t.column(TIGHT_GAP, &[head, value])
}

/// The header: the title and the current activity status under it.
pub fn header(t: &mut Tree, s: &State) -> u32 {
    let title = t.text("Xenon", TITLE_PX);
    t.bold(title);
    let (caption, tone) = match &s.status {
        Some(status) if status.running() => {
            if active(status) {
                ("Working".to_string(), Tone::Accent)
            } else {
                ("Idle".to_string(), Tone::Muted)
            }
        }
        Some(_) => ("Not running".to_string(), Tone::Error),
        None => ("No data yet".to_string(), Tone::Muted)
    };
    let caption = t.text(&caption, CAPTION_PX);
    t.tone(caption, tone);
    let words = t.column(TIGHT_GAP, &[title, caption]);
    t.grow(words);
    let glyph = t.icon("server", HEADER_ICON_PX);
    t.tone(glyph, tone);
    t.row(ROW_GAP, &[glyph, words])
}

/// The quiet hint for a tab that has no status yet.
pub fn no_data(t: &mut Tree) -> u32 {
    let hint = t.text("No data yet", CAPTION_PX);
    t.tone(hint, Tone::Muted);
    hint
}

/// The offline block: the reason the surface shows no figures — the server
/// does not run, or the files never arrived — and the Retry that asks the
/// pipeline right away. No meter and no old values live here. The buttons
/// carry no node id: the host draws the focus ring as a square border on
/// every node with an id, and a square ring around a pill button reads as
/// broken; an id-less button stays click-only.
pub fn offline(t: &mut Tree, s: &State) -> u32 {
    let (reason, tone) = match &s.status {
        Some(_) => ("Server not running", Tone::Error),
        None => ("No data yet", Tone::Muted)
    };
    let reason = t.text(reason, CAPTION_PX);
    t.tone(reason, tone);
    let button = t.add(K::Button, "Retry");
    let n = t.node(button);
    n.action = "refresh".into();
    n.style.tone = Tone::Accent;
    let retry_row = trailing(t, button);
    t.column(TIGHT_GAP, &[reason, retry_row])
}

/// The segmented control that switches a surface between status and log.
/// `prefix` keeps the widget's and the panel's controls apart. The node
/// carries no id, for the reason the offline block's doc gives: the host
/// rings every node with an id in a square border.
pub fn tab_choice(t: &mut Tree, tab: crate::state::Tab, prefix: &str) -> u32 {
    let node = t.add(K::Choice, "");
    let n = t.node(node);
    n.action = format!("{prefix}-tab");
    n.options = vec![
        ui::OptionItem {
            value: "status".into(),
            label: "Status".into()
        },
        ui::OptionItem {
            value: "model".into(),
            label: "Model".into()
        },
        ui::OptionItem {
            value: "log".into(),
            label: "Log".into()
        },
    ];
    n.index = match tab {
        crate::state::Tab::Status => 0,
        crate::state::Tab::Model => 1,
        crate::state::Tab::Log => 2
    };
    node
}

/// "Updated … ago", or a warning when the data stopped coming, with the
/// Refresh button while the server runs and the Choose folder button while
/// no status arrived. The buttons carry no node id, for the reason the
/// offline block's doc gives.
pub fn footer(t: &mut Tree, s: &State) -> u32 {
    let age = s.status.as_ref().map_or(0, |status| {
        host::now_unix_ms().saturating_sub(status.updated_ms())
    });
    let note = s.note.as_str();
    let have_status = s.status.is_some();
    let had_note = !note.is_empty();
    let summary = if had_note {
        note.to_string()
    } else if age > STALE_MS {
        format!(
            "Updated {} ago — the xenon widget timer may be off",
            ago(age)
        )
    } else {
        format!("Updated {} ago", ago(age))
    };
    let mut kids = Vec::new();
    let text = t.text(&summary, CAPTION_PX);
    let warning = had_note || age > STALE_MS;
    t.tone(text, if warning { Tone::Warning } else { Tone::Muted });
    kids.push(text);
    if !have_status {
        let hint = t.text(
            "Pick the folder ~/.local/state/xenon/widget in the chooser.",
            CAPTION_PX
        );
        t.tone(hint, Tone::Muted);
        kids.push(hint);
        let button = t.add(K::Button, "Choose folder…");
        let n = t.node(button);
        n.action = "choose".into();
        n.style.tone = Tone::Muted;
        kids.push(trailing(t, button));
    } else if s.status.as_ref().is_some_and(Status::running) {
        let button = t.add(K::Button, "Refresh");
        let n = t.node(button);
        n.action = "refresh".into();
        n.style.tone = Tone::Accent;
        kids.push(trailing(t, button));
    }
    t.column(TIGHT_GAP, &kids)
}
