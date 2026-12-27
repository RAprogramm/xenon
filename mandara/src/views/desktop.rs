// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The desktop widget: the segmented tabs, the active half and the footer.

use num_traits::ToPrimitive;

use super::{
    CAPTION_PX, HERO_PX, METER_MAX_PX, ROW_GAP, TIGHT_GAP, VALUE_PX, footer, line, log::log_body,
    no_data, offline, tab_choice, tile
};
use crate::{
    files::Status,
    format::{active, chats, counter_grouped, generated, grouped, or_zero, pool_label, uptime_of},
    mandara::plugin::{
        types::Tone,
        ui::{self, Kind as K}
    },
    state::{State, Tab},
    tree::Tree
};

/// The desktop widget: the segmented tabs, the active half and the footer.
pub fn desktop(s: &State, context: &ui::Context) -> ui::View {
    let mut t = Tree::default();
    let choice = tab_choice(&mut t, s.tab, "widget");
    let body = match s.tab {
        Tab::Status => status_body(&mut t, s, context),
        Tab::Model => match &s.status {
            Some(status) => super::panel::model_group(&mut t, status),
            None => no_data(&mut t)
        },
        Tab::Log => log_body(&mut t, &s.log, context.height)
    };
    let footer = footer(&mut t, s);
    let root = t.column(ROW_GAP, &[choice, body, footer]);
    t.view(root, "")
}

/// The status half of the widget: the engine card with the glanceable
/// number, the tiles grid, and the hardware telemetry group while the
/// server runs; the short offline block otherwise. The model lives in the
/// model tab, not here.
fn status_body(t: &mut Tree, s: &State, context: &ui::Context) -> u32 {
    let Some(status) = s.status.as_ref().filter(|status| status.running()) else {
        return offline(t, s);
    };
    let mut rows = Vec::new();
    let decode = status.number("DECODE_TOK_S");
    let (hero, unit, tone) = if decode > 0.0 {
        (format!("{decode:.0}"), "tok/s", Tone::Success)
    } else if active(status) {
        ("Working".to_string(), "", Tone::Success)
    } else {
        ("Idle".to_string(), "", Tone::Muted)
    };
    let hero = t.text(&hero, HERO_PX);
    t.bold(hero);
    t.tone(hero, tone);
    let mut hero_row = vec![hero];
    if !unit.is_empty() {
        let unit = t.text(unit, VALUE_PX);
        t.tone(unit, Tone::Muted);
        hero_row.push(unit);
    }
    let hero_row = t.row(TIGHT_GAP, &hero_row);
    let caption = t.text(&server_caption(status), CAPTION_PX);
    t.tone(caption, Tone::Muted);
    let meter_card_rows = vec![hero_row, caption, meter_row(t, status, context.width)];
    rows.push(t.card(&meter_card_rows));
    let cols = if context.width >= 280.0 || context.width == 0.0 {
        2
    } else {
        1
    };
    let requests = tile(t, "list", "Requests", &counter_grouped(status, "REQUESTS"));
    let chats = tile(t, "messages", "Chats", &chats(status));
    let queued = tile(t, "hourglass", "Queued", or_zero(status.get("QUEUED")));
    let generated = tile(t, "sparkles", "Generated", &generated(status));
    let tiles = t.grid(cols, ROW_GAP, &[requests, chats, queued, generated]);
    rows.push(tiles);
    let temperature = line(
        t,
        "layers",
        "Temperature",
        &degrees(status.get("GPU_TEMP_C"))
    );
    let power = line(t, "bolt", "Power", &watts(status.get("GPU_POWER_W")));
    let busy = line(t, "sparkles", "GPU busy", &percent(status.get("GPU_BUSY")));
    let telemetry = t.group(&[temperature, power, busy]);
    rows.push(telemetry);
    t.column(ROW_GAP, &rows)
}

/// The server's own caption: the engine version and the uptime the
/// container reports, as one muted line under the glanceable number.
fn server_caption(status: &Status) -> String {
    let mut parts = Vec::new();
    let version = status.get("VERSION");
    if !version.is_empty() {
        parts.push(format!("v{version}"));
    }
    let uptime = uptime_of(status);
    if !uptime.is_empty() {
        parts.push(uptime);
    }
    if parts.is_empty() {
        return "—".to_string();
    }
    parts.join(" · ")
}

/// The degrees a Celsius reading turns into, empty when missing.
fn degrees(celsius: &str) -> String {
    celsius
        .parse::<f64>()
        .map_or_else(|_| String::new(), |value| format!("{value:.0} °C"))
}

/// The watts a watt reading turns into, empty when missing.
fn watts(watts: &str) -> String {
    watts
        .parse::<f64>()
        .map_or_else(|_| String::new(), |value| format!("{value:.0} W"))
}

/// The percent a 0..100 reading turns into, empty when missing.
fn percent(value: &str) -> String {
    value
        .parse::<f64>()
        .map_or_else(|_| String::new(), |value| format!("{value:.0} %"))
}

/// The KV meter under the tiles, as wide as the widget leaves.
fn meter_row(t: &mut Tree, status: &Status, width: f32) -> u32 {
    let used = status.number("KV_USED");
    let total = status.number("KV_TOTAL");
    let share = if total > 0.0 {
        (used / total).clamp(0.0, 1.0).to_f32().unwrap_or(0.0)
    } else {
        0.0
    };
    let node = t.add(K::Meter, "");
    let n = t.node(node);
    n.value = share;
    n.style.width = if width > 0.0 {
        (width - 40.0).clamp(120.0, METER_MAX_PX)
    } else {
        METER_MAX_PX
    };
    n.hint = format!(
        "{pool}: {fill} of {capacity} positions",
        pool = pool_label(status),
        fill = grouped(&used.to_string()),
        capacity = grouped(&total.to_string())
    );
    let row = t.row(0.0, &[node]);
    t.grow(row);
    row
}

#[cfg(test)]
mod tests {
    use super::{desktop, server_caption};
    use crate::{
        files::Status,
        mandara::plugin::{
            types::Tone,
            ui::{self, Kind, Surface}
        },
        state::State,
        with_host_clock
    };

    fn desktop_context() -> ui::Context {
        ui::Context {
            surface:  Surface::Desktop,
            outlet:   "status".to_string(),
            instance: String::new(),
            width:    340.0,
            height:   0.0,
            numerals: String::new(),
            calendar: String::new(),
            language: String::new()
        }
    }

    #[test]
    fn the_widget_hero_carries_the_window_speed_and_the_down_server_names_it() {
        let context = desktop_context();
        with_host_clock(|| {
            let running = State {
                status: Some(Status::parse("RUNNING=1\nIN_FLIGHT=1\nDECODE_TOK_S=86.3")),
                ..Default::default()
            };
            let view = desktop(&running, &context);
            let hero = view
                .nodes
                .iter()
                .find(|n| matches!(n.kind, Kind::Text) && n.text == "86")
                .expect("the hero carries the window speed");
            assert!(hero.style.bold, "the hero reads from across the room");
            assert_eq!(hero.style.tone, Tone::Success);
            let down = State {
                status: Some(Status::parse("RUNNING=0")),
                ..Default::default()
            };
            let view = desktop(&down, &context);
            let texts = view
                .nodes
                .iter()
                .filter(|n| matches!(n.kind, Kind::Text))
                .map(|n| n.text.as_str())
                .collect::<Vec<_>>();
            assert!(
                texts.contains(&"Server not running"),
                "the offline block names the reason"
            );
            assert!(
                view.nodes.iter().any(|n| matches!(n.kind, Kind::Button)),
                "the offline block offers the Retry"
            );
        });
    }

    #[test]
    fn the_widget_caption_names_the_version_and_the_uptime_and_no_model() {
        let status =
            Status::parse("RUNNING=1\nVERSION=0.8.1\nCONTAINER=Up 3 hours\nMODEL=qwen4-35b");
        assert_eq!(server_caption(&status), "v0.8.1 · Up 3 hours");
        let status = Status::parse("RUNNING=1");
        assert_eq!(server_caption(&status), "—");
    }

    #[test]
    fn the_widget_meter_names_the_programs_pool_under_a_loom_program() {
        let context = desktop_context();
        with_host_clock(|| {
            let status = Status::parse(
                "RUNNING=1\nKV_TYPE=loom\nKV_USED=131072\nKV_TOTAL=262144\nVERSION=\n"
            );
            let s = State {
                status: Some(status),
                ..Default::default()
            };
            let view = desktop(&s, &context);
            let hint = view
                .nodes
                .iter()
                .find(|n| matches!(n.kind, Kind::Meter))
                .map_or("", |n| n.hint.as_str());
            assert!(
                hint.contains("Program pool"),
                "the meter names the program's pool: {hint}"
            );
        });
    }
}
