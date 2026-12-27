// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The floating panel: the header, the segmented tabs, the status and model
//! groups, the log tab and the footer.

use num_traits::ToPrimitive;

use super::{
    CAPTION_PX, ICON_PX, INDENT_PX, ROW_GAP, SECTION_GAP, TIGHT_GAP, TILE_ICON_PX, VALUE_PX,
    footer, header, line, log::log_panel, offline, tab_choice, tile
};
use crate::{
    files::Status,
    format::{
        busy_text, compactions_text, context_used, counter_grouped, drafter_text, generated,
        grouped, or_dash, or_zero, rate_avg, rate_now, share, vision_text
    },
    mandara::plugin::{
        types::Tone,
        ui::{self, Kind as K}
    },
    state::{State, Tab},
    tree::Tree
};

/// The panel: the header, the segmented tabs, the active tab's body and the
/// footer.
pub fn panel(s: &State) -> ui::View {
    let mut t = Tree::default();
    let choice = tab_choice(&mut t, s.panel_tab, "panel");
    let mut rows = vec![header(&mut t, s), choice];
    match s.panel_tab {
        Tab::Status => match &s.status {
            Some(status) if status.running() => {
                rows.push(status_group(&mut t, status, s.npu_open));
            }
            _ => {
                rows.push(offline(&mut t, s));
            }
        },
        Tab::Model => {
            if let Some(status) = &s.status {
                rows.push(model_group(&mut t, status));
            }
        }
        Tab::Log => rows.push(log_panel(&mut t, s))
    }
    rows.push(footer(&mut t, s));
    let root = t.column(SECTION_GAP, &rows);
    t.view(root, "")
}

/// The status half of the server in one group: the model as the group's
/// subtitle, the two speed cards with the window figure large, the chats
/// scale, the queue only while it holds a request, the load the KV pool
/// carries, and the NPU row last with its sidecar list under it when the
/// chevron opens it.
fn status_group(t: &mut Tree, status: &Status, npu_open: bool) -> u32 {
    let mut rows = vec![model_subtitle(t, status), speed_cards(t, status)];
    rows.push(line(t, "messages", "Chats", &chats_of(status)));
    if status.number("QUEUED") > 0.0 {
        rows.push(line(
            t,
            "hourglass",
            "Queued",
            or_zero(status.get("QUEUED"))
        ));
    }
    rows.push(line(t, "clock", "Busy for", &busy_text(status)));
    rows.push(kv_row(t, status));
    rows.push(line(t, "search", "Search", or_dash(status.get("SEARCH"))));
    rows.push(npu_row(t, status, npu_open));
    if npu_open {
        rows.push(sidecar_grid(t, status));
    }
    t.group(&rows)
}

/// The model the server runs as the group's subtitle: a muted label over
/// the name, not a row of the list.
fn model_subtitle(t: &mut Tree, status: &Status) -> u32 {
    let label = t.text("Model", CAPTION_PX);
    t.tone(label, Tone::Muted);
    let name = t.text(or_dash(status.get("MODEL")), VALUE_PX);
    t.bold(name);
    t.column(TIGHT_GAP, &[label, name])
}

/// The chats as the scale it is: how many run of the slots the engine
/// holds.
fn chats_of(status: &Status) -> String {
    format!(
        "{} of {}",
        or_zero(status.get("IN_FLIGHT")),
        or_dash(status.get("SLOTS"))
    )
}

/// The two speed cards side by side: Decode and Prefill.
fn speed_cards(t: &mut Tree, status: &Status) -> u32 {
    let decode = speed_card(
        t,
        "zap",
        "Decode",
        status,
        "DECODE_TOK_S",
        "DECODE_AVG_TOK_S"
    );
    let prefill = speed_card(
        t,
        "gauge",
        "Prefill",
        status,
        "PROMPT_TOK_S",
        "PROMPT_AVG_TOK_S"
    );
    t.grid(2, ROW_GAP, &[decode, prefill])
}

/// One speed card: the figure of the window that just ran, large and bold,
/// with the lifetime average as a muted caption under it.
///
/// A plain column, not a `card` node: Mandara draws the person's Components
/// card outline around every card, and the pair reads as a pair inside the
/// group without one.
fn speed_card(
    t: &mut Tree,
    icon: &str,
    label: &str,
    status: &Status,
    now: &str,
    avg: &str
) -> u32 {
    let glyph = t.icon(icon, TILE_ICON_PX);
    t.tone(glyph, Tone::Muted);
    let label = t.text(label, CAPTION_PX);
    t.tone(label, Tone::Muted);
    let head = t.row(TIGHT_GAP, &[glyph, label]);
    let value = t.text(&rate_now(status, now), VALUE_PX);
    t.bold(value);
    let caption = t.text(&format!("avg {}", rate_avg(status, avg)), CAPTION_PX);
    t.tone(caption, Tone::Muted);
    t.column(TIGHT_GAP, &[head, value, caption])
}

/// One meter row: a muted label, the share as a bar, and its figure at the
/// trailing edge. Warning-toned once the share passes seven tenths.
fn meter_row(t: &mut Tree, label: &str, used: f64, total: f64, hint: String) -> u32 {
    let fill = if total > 0.0 {
        (used / total).clamp(0.0, 1.0).to_f32().unwrap_or(0.0)
    } else {
        0.0
    };
    let tone = if total > 0.0 && used / total >= 0.7 {
        Tone::Warning
    } else {
        Tone::Normal
    };
    let label = t.text(label, 0.0);
    t.tone(label, Tone::Muted);
    let meter = t.add(K::Meter, "");
    let node = t.node(meter);
    node.value = fill;
    node.style.tone = tone;
    node.hint = hint;
    t.grow(meter);
    let value = t.text(&share(used, total), 0.0);
    t.tone(value, tone);
    let row = t.row(ROW_GAP, &[label, meter, value]);
    t.grow(row);
    row
}

/// The KV cache as a meter of the pool's positions.
fn kv_row(t: &mut Tree, status: &Status) -> u32 {
    let used = status.number("KV_USED");
    let total = status.number("KV_TOTAL");
    let hint = format!(
        "KV cache: {} of {} positions",
        grouped(&used.to_string()),
        grouped(&total.to_string())
    );
    meter_row(t, "KV cache", used, total, hint)
}

/// The context one request holds as a meter of the window the model carries.
fn context_row(t: &mut Tree, status: &Status) -> u32 {
    let used = status.number("CONTEXT_USED");
    let total = status.number("CONTEXT");
    let hint = format!("Context: {}", context_used(status));
    meter_row(t, "Context", used, total, hint)
}

/// The NPU sidecar row: the count with a chevron, and the names of the
/// sidecars when the chevron opens the list.
fn npu_row(t: &mut Tree, status: &Status, open: bool) -> u32 {
    let sidecars = status.get("NPU");
    let count = if sidecars.is_empty() {
        "0".to_string()
    } else {
        (sidecars.split(',').count()).to_string()
    };
    let glyph = t.icon("cpu", ICON_PX);
    t.tone(glyph, Tone::Muted);
    let label = t.text("NPU sidecars", 0.0);
    t.tone(label, Tone::Muted);
    t.node(label).action = "npu".into();
    let spacer = t.add(K::Spacer, "");
    let count = t.text(&count, 0.0);
    t.node(count).action = "npu".into();
    let chevron = t.icon(if open { "chevron-up" } else { "chevron-down" }, ICON_PX);
    t.tone(chevron, Tone::Muted);
    t.node(chevron).action = "npu".into();
    let row = t.row(ROW_GAP, &[glyph, label, spacer, count, chevron]);
    t.grow(row);
    row
}

/// The sidecar names under an opened NPU row: an indented grid, two
/// names to a line, so the whole list stays inside the panel.
fn sidecar_grid(t: &mut Tree, status: &Status) -> u32 {
    let names: Vec<u32> = status
        .get("NPU")
        .split(',')
        .filter(|name| !name.is_empty())
        .map(|name| t.text(name, super::SIDECAR_PX))
        .collect();
    let grid = t.grid(2, TIGHT_GAP, &names);
    let step = t.indent(INDENT_PX);
    t.row(ROW_GAP, &[step, grid])
}

/// The model tab, on the status group's hierarchy: the model as the
/// group's subtitle, the two windows it fills as meters, the facts that
/// fit one caption, and the counters it has served as tiles.
pub fn model_group(t: &mut Tree, status: &Status) -> u32 {
    let rows = vec![
        model_subtitle(t, status),
        context_row(t, status),
        kv_row(t, status),
        facts_caption(t, status),
        counter_tiles(t, status),
    ];
    t.group(&rows)
}

/// The version, the KV dtype and the vision tower as one muted caption:
/// three facts that read as a line, not as three rows.
fn facts_caption(t: &mut Tree, status: &Status) -> u32 {
    let caption = t.text(
        &format!(
            "v{version} · KV {dtype} · vision {vision}",
            version = or_dash(status.get("VERSION")),
            dtype = or_dash(status.get("KV_TYPE")),
            vision = vision_text(status)
        ),
        CAPTION_PX
    );
    t.tone(caption, Tone::Muted);
    caption
}

/// The counters the model has served: two tiles to a line.
fn counter_tiles(t: &mut Tree, status: &Status) -> u32 {
    let tiles = [
        tile(t, "sparkles", "Generated", &generated(status)),
        tile(t, "list", "Requests", &counter_grouped(status, "REQUESTS")),
        tile(t, "tiles", "Compactions", &compactions_text(status)),
        tile(t, "bolt", "Drafter", &drafter_text(status))
    ];
    t.grid(2, ROW_GAP, &tiles)
}
