// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The desktop widget: the segmented tabs, the active half and the footer.

use num_traits::ToPrimitive;

use super::{
    CAPTION_PX, HERO_PX, METER_MAX_PX, ROW_GAP, TIGHT_GAP, TILE_ICON_PX, VALUE_PX, footer, line,
    log::log_body, no_data, tab_choice
};
use crate::{
    files::Status,
    format::{active, chats, generated, grouped, kv_share, or_dash, or_zero},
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
/// number, the tiles grid, and the hardware telemetry group.
fn status_body(t: &mut Tree, s: &State, context: &ui::Context) -> u32 {
    let mut rows = Vec::new();
    let (hero, unit, tone) = match &s.status {
        Some(status) if status.running() => {
            let decode = status.number("DECODE_AVG_TOK_S");
            if decode > 0.0 {
                (format!("{decode:.0}"), "tok/s", Tone::Success)
            } else if active(status) {
                ("Working".to_string(), "", Tone::Success)
            } else {
                ("Idle".to_string(), "", Tone::Muted)
            }
        }
        Some(_) => ("Down".to_string(), "", Tone::Error),
        None => ("No data".to_string(), "", Tone::Muted)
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
    let caption = s.status.as_ref().map_or_else(
        || "Waiting for the status files".to_string(),
        |status| {
            format!(
                "{} · v{}",
                or_dash(status.get("MODEL")),
                or_dash(status.get("VERSION"))
            )
        }
    );
    let caption = t.text(&caption, CAPTION_PX);
    t.tone(caption, Tone::Muted);
    let mut meter_card_rows = vec![hero_row, caption];
    if let Some(status) = &s.status {
        meter_card_rows.push(meter_row(&mut *t, status, context.width));
    }
    rows.push(t.card(&meter_card_rows));
    if let Some(status) = &s.status {
        let cols = if context.width >= 280.0 || context.width == 0.0 {
            2
        } else {
            1
        };
        let kv = tile(&mut *t, "memory", "KV cache", &kv_share(status));
        let chats = tile(&mut *t, "messages", "Chats", &chats(status));
        let queued = tile(
            &mut *t,
            "hourglass",
            "Queued",
            or_zero(status.get("QUEUED"))
        );
        let generated = tile(&mut *t, "sparkles", "Generated", &generated(status));
        let tiles = t.grid(cols, ROW_GAP, &[kv, chats, queued, generated]);
        rows.push(tiles);
        let temperature = line(
            t,
            "layers",
            "Temperature",
            &degrees(status.get("GPU_TEMP_C"))
        );
        let power = line(t, "bolt", "Power", &watts(status.get("GPU_POWER_W")));
        let busy = line(t, "sparkles", "GPU busy", &percent(status.get("GPU_BUSY")));
        let gtt = line(
            t,
            "memory",
            "Unified memory",
            &gib_both(status.get("GTT_USED_GIB"), status.get("GTT_TOTAL_GIB"))
        );
        let telemetry = t.group(&[temperature, power, busy, gtt]);
        rows.push(telemetry);
    }
    t.column(ROW_GAP, &rows)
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

/// The used and total GiB as one readable pair, empty when either misses.
fn gib_both(used: &str, total: &str) -> String {
    match (used.parse::<f64>(), total.parse::<f64>()) {
        (Ok(used), Ok(total)) => format!("{used:.1} of {total:.0} GiB"),
        _ => String::new()
    }
}

/// One stat tile: an icon beside a muted label, over its bold value.
fn tile(t: &mut Tree, icon: &str, label: &str, value: &str) -> u32 {
    let glyph = t.icon(icon, TILE_ICON_PX);
    t.tone(glyph, Tone::Muted);
    let label = t.text(label, CAPTION_PX);
    t.tone(label, Tone::Muted);
    let head = t.row(TIGHT_GAP, &[glyph, label]);
    let value = t.text(value, VALUE_PX);
    t.bold(value);
    t.column(TIGHT_GAP, &[head, value])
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
        "KV cache: {} of {} positions",
        grouped(&used.to_string()),
        grouped(&total.to_string())
    );
    let row = t.row(0.0, &[node]);
    t.grow(row);
    row
}
