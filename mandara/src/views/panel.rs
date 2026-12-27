// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The floating panel: the header, the segmented tabs, the tab bodies and
//! the footer. What each tab carries, and only there:
//!
//! * **Status** — the server: its address and uptime, the two speed rows, the
//!   chats and queue scales, the busy time, the KV pool meter, the engine facts
//!   and the served counters.
//! * **Model** — the model: its name and the facts the weights folder declares,
//!   the context it fills, the drafter, and the other models the server serves.
//! * **Log** — the folded log tail.
//!
//! No field lives on two tabs: a field joins the tab of the thing it
//! describes, the server's on Status and the model's on Model.

use num_traits::ToPrimitive;

use super::{
    CAPTION_PX, ICON_PX, ROW_GAP, SECTION_GAP, TIGHT_GAP, TILE_ICON_PX, VALUE_PX, footer, header,
    line, log::log_panel, no_data, offline, tab_choice, tile
};
use crate::{
    files::Status,
    format::{
        address_of, busy_text, compactions_text, context_used, counter_grouped, drafter_text,
        generated, grouped, model_facts_text, or_dash, or_zero, pool_label, rate_avg, rate_now,
        share, uptime_of, vision_text
    },
    mandara::plugin::{
        types::Tone,
        ui::{self, Kind as K}
    },
    state::{State, Tab},
    tree::Tree
};

/// The panel: the header, the segmented tabs, the active tab's body in a
/// scroll area of `body` px, and the footer.
///
/// The body scrolls: the host opens the panel at the height the manifest
/// declares and gives no more, so a tab that grows past its body — the model
/// list opened, a long tail — scrolls instead of being cut.
pub fn panel(s: &State, body: f32) -> ui::View {
    let mut t = Tree::default();
    let choice = tab_choice(&mut t, s.panel_tab, "panel");
    let mut rows = vec![header(&mut t, s), choice];
    let content = match s.panel_tab {
        Tab::Status => match &s.status {
            Some(status) if status.running() => status_group(&mut t, status),
            _ => offline(&mut t, s)
        },
        Tab::Model => match &s.status {
            Some(status) => model_group(&mut t, status),
            None => no_data(&mut t)
        },
        Tab::Log => log_panel(&mut t, s)
    };
    let scroll = t.scroll(&[content]);
    t.node(scroll).style.height = body;
    rows.push(scroll);
    rows.push(footer(&mut t, s));
    let root = t.column(SECTION_GAP, &rows);
    t.view(root, "")
}

/// The server half of the plugin in one group, in this order: the address
/// and the uptime, the two speed rows with the window figure large and the
/// lifetime average under it, the chats scale, the queue only while it
/// holds a request, the busy time, the KV pool meter, the engine facts and
/// the counters it has served. The model lives in its own tab, not here.
fn status_group(t: &mut Tree, status: &Status) -> u32 {
    let mut rows = vec![server_line(t, status), speed_cards(t, status)];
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
    rows.push(facts_caption(t, status));
    rows.push(counter_rows(t, status));
    t.group(&rows)
}

/// The server's own line: the address it listens on and the uptime the
/// container reports, as one muted caption.
fn server_line(t: &mut Tree, status: &Status) -> u32 {
    let mut parts = Vec::new();
    let address = address_of(status);
    if !address.is_empty() {
        parts.push(address);
    }
    let uptime = uptime_of(status);
    if !uptime.is_empty() {
        parts.push(uptime);
    }
    let text = if parts.is_empty() {
        "—".to_string()
    } else {
        parts.join(" · ")
    };
    let line = t.text(&text, CAPTION_PX);
    t.tone(line, Tone::Muted);
    line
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

/// The two speeds one under the other, each a full-width row: Decode and
/// Prefill.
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
    t.column(ROW_GAP, &[decode, prefill])
}

/// One speed card: the figure of the window that just ran, large and bold,
/// with the lifetime average as a muted caption under it.
///
/// A plain column, not a `card` node: Mandara draws the person's Components
/// card outline around every card, and the two speeds read as two rows
/// inside the group without one.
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
/// trailing edge. Warning-toned once the share passes nine tenths.
fn meter_row(t: &mut Tree, label: &str, used: f64, total: f64, hint: String) -> u32 {
    let fill = if total > 0.0 {
        (used / total).clamp(0.0, 1.0).to_f32().unwrap_or(0.0)
    } else {
        0.0
    };
    let tone = if total > 0.0 && used / total >= 0.9 {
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

/// The KV pool as a meter of its positions: a Loom program's pool is the
/// program's own, so the row names it the program's pool.
fn kv_row(t: &mut Tree, status: &Status) -> u32 {
    let used = status.number("KV_USED");
    let total = status.number("KV_TOTAL");
    let pool = pool_label(status);
    let hint = format!(
        "{pool}: {fill} of {capacity} positions",
        fill = grouped(&used.to_string()),
        capacity = grouped(&total.to_string())
    );
    meter_row(t, pool, used, total, hint)
}

/// The context one request holds as a meter of the window the model carries.
fn context_row(t: &mut Tree, status: &Status) -> u32 {
    let used = status.number("CONTEXT_USED");
    let total = status.number("CONTEXT");
    let hint = format!("Context: {}", context_used(status));
    meter_row(t, "Context", used, total, hint)
}

/// The engine facts as one muted caption: the version and the KV dtype.
/// The version part stays out when the document carries none — a Loom
/// program runs on the package's own runtime, and the document names no
/// version for an engine the image does not carry.
fn facts_caption(t: &mut Tree, status: &Status) -> u32 {
    let mut parts = Vec::new();
    let version = status.get("VERSION");
    if !version.is_empty() {
        parts.push(format!("v{version}"));
    }
    let kv_type = status.get("KV_TYPE");
    if !kv_type.is_empty() {
        parts.push(format!("KV {kv_type}"));
    }
    let text = if parts.is_empty() {
        "—".to_string()
    } else {
        parts.join(" · ")
    };
    let caption = t.text(&text, CAPTION_PX);
    t.tone(caption, Tone::Muted);
    caption
}

/// The counters the server has served: one full-width row each, the label
/// at the leading edge and the bold figure at the trailing edge.
fn counter_rows(t: &mut Tree, status: &Status) -> u32 {
    let rows = [
        counter_row(t, "list", "Requests", &counter_grouped(status, "REQUESTS")),
        counter_row(t, "sparkles", "Generated", &generated(status)),
        counter_row(t, "tiles", "Compactions", &compactions_text(status))
    ];
    t.column(ROW_GAP, &rows)
}

/// One counter row: the icon and the muted label at the leading edge, the
/// bold figure at the trailing edge, the row spanning the full width.
fn counter_row(t: &mut Tree, icon: &str, label: &str, value: &str) -> u32 {
    let glyph = t.icon(icon, ICON_PX);
    t.tone(glyph, Tone::Muted);
    let label = t.text(label, 0.0);
    t.tone(label, Tone::Muted);
    let spacer = t.add(K::Spacer, "");
    let value = t.text(value, 0.0);
    t.bold(value);
    let row = t.row(ROW_GAP, &[glyph, label, spacer, value]);
    t.grow(row);
    row
}

/// The model half of the plugin, on the status hierarchy: the model it
/// serves as a card — its heading with the facts under it, the context it
/// fills as a meter and the drafter as a tile inside the card's rim — and
/// every other model the server serves in a list under it. The model name
/// lives here and only here; the KV pool is server info and lives on the
/// status tab.
pub fn model_group(t: &mut Tree, status: &Status) -> u32 {
    let rows = model_rows(status);
    let served = served_of(&rows, status);
    let served_rows = vec![
        model_heading(t, status),
        model_caption(t, status),
        context_row(t, status),
        drafter_tile(t, status),
    ];
    let others = rows
        .iter()
        .filter(|row| !served.is_some_and(|own| own.id == row.id))
        .collect::<Vec<_>>();
    let mut groups = vec![t.card(&served_rows)];
    if !others.is_empty() {
        groups.push(models_list(t, &others));
    }
    t.column(SECTION_GAP, &groups)
}

/// One model row of the document: the fields the server's own artifacts
/// state, joined by `|` in `MODELS`.
struct ModelRow<'a> {
    id:         &'a str,
    name:       &'a str,
    task:       &'a str,
    backend:    &'a str,
    context:    &'a str,
    modalities: &'a str
}

/// The model rows of the document, in the order the server listed them.
fn model_rows(status: &Status) -> Vec<ModelRow<'_>> {
    status
        .get("MODELS")
        .split('\u{1F}')
        .filter_map(|row| {
            let fields = row.split('|').collect::<Vec<_>>();
            let [id, name, task, backend, context, modalities] = fields.as_slice() else {
                return None;
            };
            if id.is_empty() {
                return None;
            }
            Some(ModelRow {
                id,
                name,
                task,
                backend,
                context,
                modalities
            })
        })
        .collect()
}

/// The row of the model the server runs: the engine's id is the registry
/// slug without its quant suffix, or the other way round.
fn served_of<'a>(rows: &'a [ModelRow<'a>], status: &Status) -> Option<&'a ModelRow<'a>> {
    let model = status.get("MODEL");
    if model.is_empty() {
        return None;
    }
    rows.iter()
        .find(|row| model.starts_with(row.id) || row.id.starts_with(model))
}

/// The model the server runs as the group's heading: a bold name, not a
/// row of a list. The name is the one the status document carries in
/// `MODEL`, the same label `xenon status` prints, so the panel and the
/// terminal never name the model differently.
fn model_heading(t: &mut Tree, status: &Status) -> u32 {
    let title = t.text(or_dash(status.get("MODEL")), VALUE_PX);
    t.bold(title);
    title
}

/// The drafter as a tile: the speculative engine beside the model and the
/// share of its tokens the engine accepted — the model's own counter, a
/// tile on the status hierarchy, not a flat row.
fn drafter_tile(t: &mut Tree, status: &Status) -> u32 {
    let tile = tile(t, "bolt", "Drafter", &drafter_text(status));
    t.grid(2, ROW_GAP, &[tile])
}

/// The model's own caption under the name: the kind when the checkpoint
/// names a Loom program, the facts the weights folder declares, and the
/// vision tower, as one muted line.
fn model_caption(t: &mut Tree, status: &Status) -> u32 {
    let mut parts = Vec::new();
    let kind = status.get("MODEL_KIND");
    if !kind.is_empty() {
        parts.push(format!("Loom {kind} program"));
    }
    let facts = model_facts_text(status);
    if !facts.is_empty() {
        parts.push(facts);
    }
    parts.push(format!("vision {}", vision_text(status)));
    let caption = t.text(&parts.join(" · "), CAPTION_PX);
    t.tone(caption, Tone::Muted);
    caption
}

/// The other models on the machine as one list: every model the server
/// serves but does not run, each row a name with the differences beside
/// it. The drafter is a tile of the served group above, not a row here.
fn models_list(t: &mut Tree, rows: &[&ModelRow]) -> u32 {
    let kids = rows.iter().map(|row| model_row(t, row)).collect::<Vec<_>>();
    t.group(&kids)
}

/// One model of the list: the bold name over its muted caption of the
/// differences, one under the other across the full width.
fn model_row(t: &mut Tree, row: &ModelRow) -> u32 {
    let name = t.text(row.name, 0.0);
    t.bold(name);
    let caption = t.text(&model_row_caption(row), CAPTION_PX);
    t.tone(caption, Tone::Muted);
    t.column(TIGHT_GAP, &[name, caption])
}

/// The differences of a model: the task it serves, the backend it runs on,
/// the window it carries and the vision tower it has, when it has them.
fn model_row_caption(row: &ModelRow) -> String {
    let mut parts = vec![row.task.to_string()];
    if row.backend == "npu" {
        parts.push("npu".to_string());
    }
    if !row.context.is_empty() {
        parts.push(format!(
            "{}k",
            row.context.parse::<u64>().unwrap_or(0) / 1000
        ));
    }
    if row.modalities.contains("image") {
        parts.push("vision".to_string());
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{files::Status, with_host_clock};

    fn status_with(pairs: &[(&str, &str)]) -> Status {
        let text = pairs
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join("\n");
        Status::parse(&text)
    }

    fn status_with_npu(names: &str) -> Status {
        status_with(&[("RUNNING", "1"), ("NPU", names)])
    }

    /// The body height the tests build the panel with: what a 594 px window
    /// leaves after its chrome.
    const BODY: f32 = 340.0;

    fn panel_with(status: Status, tab: Tab) -> ui::View {
        with_host_clock(|| {
            let s = State {
                status: Some(status),
                panel_tab: tab,
                ..Default::default()
            };
            panel(&s, BODY)
        })
    }

    fn texts_of(view: &ui::View) -> Vec<&str> {
        view.nodes
            .iter()
            .filter(|node| matches!(node.kind, K::Text))
            .map(|node| node.text.as_str())
            .collect()
    }

    #[test]
    fn the_model_list_names_every_model_the_server_serves_but_does_not_run() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("MODEL", "halogen-qwen4-35b-a3b-ht5"),
            (
                "MODELS",
                "halogen-qwen4-35b-a3b|Main|chat|gpu|262144|text+image\u{1F}decider-0.8b|decider-0.8b|decision|npu||"
            )
        ]);
        let view = panel_with(status, Tab::Model);
        let texts = texts_of(&view);
        assert!(
            texts.contains(&"halogen-qwen4-35b-a3b-ht5"),
            "the card names the model the way the status does"
        );
        assert!(texts.contains(&"decider-0.8b"), "the other models list");
        assert!(texts.contains(&"decision · npu"));
        assert!(
            !texts.contains(&"Main"),
            "the served model's display name does not replace the status label"
        );
        assert!(
            !texts.contains(&"chat · 262k · vision"),
            "the served model does not list itself twice"
        );
    }

    #[test]
    fn the_panel_body_sits_in_a_scroll_of_the_height_the_window_leaves() {
        let status = status_with_npu("dflash2,dflash3");
        let view = panel_with(status, Tab::Status);
        let scroll = view
            .nodes
            .iter()
            .find(|n| matches!(n.kind, K::Scroll))
            .expect("the body sits in a scroll");
        assert_eq!(
            scroll.style.height, BODY,
            "the area carries the height the window leaves"
        );
        assert!(
            !scroll.style.grow,
            "the host sizes the area by its height, not by growth"
        );
        let body = &view.nodes[scroll.children[0] as usize];
        assert!(matches!(body.kind, K::Group));
    }

    #[test]
    fn the_server_line_names_the_address_and_the_uptime() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("PORT", "8731"),
            ("CONTAINER", "Up 3 hours")
        ]);
        let view = panel_with(status, Tab::Status);
        assert!(texts_of(&view).contains(&"localhost:8731 · Up 3 hours"));
    }

    #[test]
    fn the_kv_pool_lives_only_in_the_status_tab() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("MODEL", "qwen4-35b"),
            ("KV_USED", "131072"),
            ("KV_TOTAL", "262144")
        ]);
        let status_tab = panel_with(status.clone(), Tab::Status);
        assert!(
            texts_of(&status_tab).contains(&"KV cache"),
            "the status tab carries the KV pool"
        );
        let model_tab = panel_with(status, Tab::Model);
        assert!(!texts_of(&model_tab).contains(&"KV cache"));
    }

    #[test]
    fn the_model_name_lives_only_in_the_model_tab() {
        let status = status_with(&[("RUNNING", "1"), ("MODEL", "qwen4-35b")]);
        let status_tab = panel_with(status.clone(), Tab::Status);
        assert!(!texts_of(&status_tab).contains(&"qwen4-35b"));
        let model_tab = panel_with(status, Tab::Model);
        assert!(texts_of(&model_tab).contains(&"qwen4-35b"));
    }

    #[test]
    fn the_model_tab_carries_the_facts_the_weights_folder_declares() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("MODEL", "qwen4-35b-a3b-ht5"),
            ("MODEL_RECIPE", "ht5"),
            ("MODEL_ARCH", "qwen4_moe"),
            ("MODEL_PARAMS", "35B"),
            ("VISION", "1")
        ]);
        let view = panel_with(status, Tab::Model);
        assert!(texts_of(&view).contains(&"ht5 · qwen4_moe · 35B · vision in use"));
    }

    #[test]
    fn the_model_tab_names_the_package_kind_under_the_served_id() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("MODEL", "my-program"),
            ("MODEL_KIND", "speech"),
            ("MODELS", "my-program|my-program|chat|gpu|262144|text")
        ]);
        let view = panel_with(status, Tab::Model);
        let texts = texts_of(&view);
        assert!(
            texts.contains(&"my-program"),
            "the card names the id the server answers as"
        );
        assert!(
            texts.contains(&"Loom speech program · vision not in use"),
            "the caption names the kind the manifest states"
        );
    }

    #[test]
    fn the_package_kind_stays_off_the_status_tab() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("MODEL", "my-program"),
            ("MODEL_KIND", "speech")
        ]);
        let status_tab = panel_with(status.clone(), Tab::Status);
        assert!(
            !texts_of(&status_tab)
                .iter()
                .any(|text| text.contains("Loom speech program")),
            "the kind is a model fact and lives on the Model tab"
        );
        let model_tab = panel_with(status, Tab::Model);
        assert!(
            texts_of(&model_tab)
                .iter()
                .any(|text| text.contains("Loom speech program")),
            "the Model tab carries the kind"
        );
    }

    #[test]
    fn the_model_tab_carries_the_context_scale_and_the_drafter_tile() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("MODEL", "qwen4-35b"),
            ("CONTEXT", "262144"),
            ("CONTEXT_USED", "65536"),
            ("KV_USED", "131072"),
            ("KV_TOTAL", "262144"),
            ("DRAFTER", "mtp"),
            ("DRAFT_TOTAL", "100"),
            ("DRAFT_ACCEPTED", "62")
        ]);
        let view = panel_with(status, Tab::Model);
        let meters = view
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, K::Meter))
            .count();
        assert_eq!(
            meters, 1,
            "the context reads as a scale; the KV pool is server info"
        );
        let texts = texts_of(&view);
        assert!(
            texts.contains(&"Drafter"),
            "the drafter reads as a tile label"
        );
        assert!(
            texts.contains(&"mtp · 62%"),
            "the tile carries the accepted share"
        );
        assert!(!texts.contains(&"Draft"), "the flat drafter row is gone");
    }

    #[test]
    fn the_model_tab_lists_nothing_beside_a_single_served_model() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("MODEL", "qwen4-35b"),
            ("MODELS", "qwen4-35b|qwen4-35b|chat|gpu|262144|text")
        ]);
        let view = panel_with(status, Tab::Model);
        let groups = view
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, K::Card))
            .count();
        assert_eq!(groups, 1, "the served model card only, no empty list");
        let list_groups = view
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, K::Group))
            .count();
        assert_eq!(list_groups, 0, "no list group beside a single served model");
    }

    #[test]
    fn the_model_tab_with_no_status_shows_a_designed_hint() {
        with_host_clock(|| {
            let s = State {
                panel_tab: Tab::Model,
                ..Default::default()
            };
            let view = panel(&s, BODY);
            let scroll = view
                .nodes
                .iter()
                .find(|n| matches!(n.kind, K::Scroll))
                .expect("the body sits in a scroll");
            let hint = &view.nodes[scroll.children[0] as usize];
            assert!(matches!(hint.kind, K::Text));
            assert_eq!(hint.text, "No data yet");
        });
    }

    #[test]
    fn a_loom_program_pool_reads_as_the_programs_own() {
        let status = status_with(&[
            ("RUNNING", "1"),
            ("KV_TYPE", "loom"),
            ("KV_USED", "131072"),
            ("KV_TOTAL", "262144")
        ]);
        let view = panel_with(status, Tab::Status);
        let texts = texts_of(&view);
        assert!(
            texts.contains(&"Program pool"),
            "the meter names the program's pool"
        );
        assert!(
            !texts.contains(&"KV cache"),
            "the cache label yields to the program's own pool"
        );
        assert!(
            texts.contains(&"KV loom"),
            "the engine caption names the cache type"
        );
    }

    #[test]
    fn the_engine_caption_drops_the_version_the_document_does_not_name() {
        let status = status_with(&[("RUNNING", "1"), ("KV_TYPE", "bf16")]);
        let view = panel_with(status, Tab::Status);
        let texts = texts_of(&view);
        assert!(texts.contains(&"KV bf16"), "the caption carries the dtype");
        assert!(
            !texts.iter().any(|text| text.starts_with("v—")),
            "no version claim without a version in the document"
        );
    }
}
