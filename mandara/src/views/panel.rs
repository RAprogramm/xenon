// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The floating panel: the header, the segmented tabs, the status and model
//! groups, the log tab and the footer.

use super::{
    ICON_PX, INDENT_PX, ROW_GAP, SECTION_GAP, TIGHT_GAP, footer, header, line, log::log_panel,
    offline, tab_choice
};
use crate::{
    files::Status,
    format::{
        busy_text, compactions_text, context_used, counter_grouped, drafter_text, generated,
        kv_share, or_dash, or_zero, rate_avg, rate_now, vision_text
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

/// The status rows of the server in one group: what runs, the speed of the
/// window that just ran beside the lifetime average, and the load its KV
/// pool carries. The NPU row is last, and the sidecar list sits under it
/// when the chevron opens it.
fn status_group(t: &mut Tree, status: &Status, npu_open: bool) -> u32 {
    let mut rows = vec![
        line(t, "package", "Model", or_dash(status.get("MODEL"))),
        line(t, "info", "Version", or_dash(status.get("VERSION"))),
        line(t, "workflow", "In flight", or_zero(status.get("IN_FLIGHT"))),
        line(t, "hourglass", "Queued", or_zero(status.get("QUEUED"))),
        line(t, "clock", "Busy for", &busy_text(status)),
        line(t, "messages", "Chats at once", or_zero(status.get("SLOTS"))),
        line(t, "zap", "Decode", &rate_now(status, "DECODE_TOK_S")),
        line(
            t,
            "zap",
            "Decode avg",
            &rate_avg(status, "DECODE_AVG_TOK_S")
        ),
        line(t, "gauge", "Prefill", &rate_now(status, "PROMPT_TOK_S")),
        line(
            t,
            "gauge",
            "Prefill avg",
            &rate_avg(status, "PROMPT_AVG_TOK_S")
        ),
        line(t, "list", "Requests", &counter_grouped(status, "REQUESTS")),
        line(t, "memory", "KV cache", &kv_share(status)),
        line(t, "search", "Search", or_dash(status.get("SEARCH"))),
        npu_row(t, status, npu_open),
    ];
    if npu_open {
        rows.push(sidecar_grid(t, status));
    }
    t.group(&rows)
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

/// The model tab: what the loaded model is and what it carries — its
/// context occupancy, its drafter, and the compactions its KV pool went
/// through.
pub fn model_group(t: &mut Tree, status: &Status) -> u32 {
    let rows = vec![
        line(t, "package", "Model", or_dash(status.get("MODEL"))),
        line(t, "layers", "Context", &context_used(status)),
        line(t, "memory", "KV dtype", or_dash(status.get("KV_TYPE"))),
        line(t, "eye", "Vision", &vision_text(status)),
        line(t, "bolt", "Drafter", &drafter_text(status)),
        line(t, "sparkles", "Generated", &generated(status)),
        line(t, "tiles", "Compactions", &compactions_text(status)),
    ];
    t.group(&rows)
}
