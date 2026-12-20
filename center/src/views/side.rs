// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The right column: the updates panel, the API endpoint rows, and the
//! journal.

use gpui::{
    Div, FontWeight, IntoElement, ParentElement, Pixels, Rgba, SharedString, Styled, div, font, px
};

use super::Scale;
use crate::{
    actions,
    snapshot::{Snapshot, UpdateKind, UpdateRow},
    strings::{Locale, t_in},
    theme::{
        AMBER, BORDER_BTN, BORDER_SOFT, GREEN, JOURNAL_TEXT, MONO_FONT, MUTED, PANEL_BG,
        PANEL_BORDER, PANEL_PADDING, PANEL_RADIUS, TEXT
    },
    widgets::{Lb, PressedButton}
};

/// One rendered update row: the sub-line text and colour, the button
/// label, and whether the row still waits for its update.
#[derive(Debug, Clone, PartialEq)]
pub struct UpdateView {
    /// The row's sub-line, e.g. «0.21.0 → 0.23.4».
    pub sub:       String,
    /// The colour the sub-line draws in.
    pub sub_color: Rgba,
    /// The button's label.
    pub btn:       String,
    /// Whether the row still waits: only these take the update click.
    pub pending:   bool
}

/// The rendered form of one update row. A row the user already pressed
/// «update» on reads as taken care of, the way the mockup marks it.
#[must_use]
pub fn update_view(row: &UpdateRow, locale: Locale, done: bool) -> UpdateView {
    match row.kind {
        UpdateKind::Update if done => UpdateView {
            sub:       format!("{} · {}", row.latest, t_in("version.current", locale)),
            sub_color: GREEN,
            btn:       t_in("upd.btn.current", locale),
            pending:   false
        },
        UpdateKind::Update => UpdateView {
            sub:       format!("{} → {}", row.installed, row.latest),
            sub_color: AMBER,
            btn:       t_in("upd.btn.update", locale),
            pending:   true
        },
        UpdateKind::Current => UpdateView {
            sub:       format!("{} · {}", row.latest, t_in("version.current", locale)),
            sub_color: GREEN,
            btn:       t_in("upd.btn.current", locale),
            pending:   false
        },
        UpdateKind::Pinned => UpdateView {
            sub:       t_in("upd.pinned", locale).replace("%v%", &row.installed),
            sub_color: MUTED,
            btn:       t_in("upd.btn.pinned", locale),
            pending:   false
        },
        UpdateKind::Own => UpdateView {
            sub:       t_in("upd.own", locale),
            sub_color: MUTED,
            btn:       t_in("upd.btn.own", locale),
            pending:   false
        }
    }
}

/// The number of rows still waiting for an update: the update rows the
/// user has not pressed «update» on yet.
#[must_use]
pub fn pending_count(rows: &[UpdateRow], done: impl Fn(&str) -> bool) -> usize {
    rows.iter()
        .filter(|row| row.kind == UpdateKind::Update && !done(&row.name))
        .count()
}

/// One update row: the name and sub-line beside the inert button.
fn update_row_view(view: &UpdateView, name: &str, sc: Scale) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(sc.px(8.0))
        .border_t_1()
        .border_color(BORDER_SOFT)
        .pt(sc.px(2.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(sc.px(1.0))
                .flex_grow(1.0)
                .min_w(px(0.0))
                .overflow_hidden()
                .child(
                    div()
                        .text_size(sc.txt(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(TEXT)
                        .text_ellipsis()
                        .overflow_hidden()
                        .child(SharedString::from(name))
                )
                .child(
                    div()
                        .font(font(MONO_FONT))
                        .text_size(sc.txt(12.0))
                        .text_color(view.sub_color)
                        .text_ellipsis()
                        .overflow_hidden()
                        .child(SharedString::from(view.sub.clone()))
                )
        )
        .child({
            let mut button = PressedButton::new(view.btn.clone())
                .size(sc.txt(13.0))
                .weight(FontWeight::BOLD)
                .pad_x(sc.px(10.0))
                .on_bg(PANEL_BG)
                .on_fg(MUTED)
                .accent(BORDER_BTN);
            if view.pending {
                let id = name.to_string();
                button = button.on_click(move |_, _, _| {
                    actions::mark_update_done(&id);
                });
            }
            button
        })
}

/// The updates panel: the header with its counter, the rows, and the
/// footnote.
#[must_use]
pub fn updates_panel(s: &Snapshot, sc: Scale) -> impl IntoElement {
    let locale = crate::strings::locale();
    let done = |name: &str| actions::update_done(name);
    let pending = pending_count(&s.updates, done);
    let (count_text, count_color) = if pending > 0 {
        (
            t_in("upd.pending", locale).replace("%n%", &pending.to_string()),
            AMBER
        )
    } else {
        (t_in("upd.all", locale), GREEN)
    };
    let rows: Vec<(String, UpdateView)> = s
        .updates
        .iter()
        .map(|row| (row.name.clone(), update_view(row, locale, done(&row.name))))
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(sc.px(4.0))
        .bg(PANEL_BG)
        .border_1()
        .border_color(PANEL_BORDER)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_baseline()
                .child(Lb::new(t_in("upd.title", locale)))
                .child(
                    div()
                        .text_size(sc.txt(12.0))
                        .text_color(count_color)
                        .child(SharedString::from(count_text))
                )
        )
        .children(
            rows.iter()
                .map(|(name, view)| update_row_view(view, name, sc))
        )
        .child(
            div()
                .text_size(sc.txt(12.0))
                .line_height(sc.px(16.0))
                .text_color(MUTED)
                .child(SharedString::from(t_in("upd.footnote", locale)))
        )
}

/// One endpoint row: the state dot, the endpoint string, and the rate.
/// The rate reads «—» until the windowed counters land in the snapshot.
fn endpoint_row(ep: &str, live: bool, sc: Scale) -> Div {
    let (dot, fg) = if live {
        (GREEN, TEXT)
    } else {
        (BORDER_BTN, crate::theme::DIM)
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(sc.px(8.0))
        .h(sc.px(24.0))
        .child(
            div()
                .size(sc.px(8.0))
                .rounded(sc.px(4.0))
                .bg(dot)
                .flex_none()
        )
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .text_color(fg)
                .flex_grow(1.0)
                .min_w(px(0.0))
                .whitespace_nowrap()
                .text_ellipsis()
                .overflow_hidden()
                .child(SharedString::from(ep))
        )
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(fg)
                .child(SharedString::from(t_in(
                    "value.missing",
                    crate::strings::locale()
                )))
        )
}

/// The eight endpoints the API answers on, in the mockup's order.
const ENDPOINTS: [&str; 8] = [
    "/v1/chat · messages · responses",
    "/v1/embeddings",
    "/v1/rerank",
    "/v1/moderations",
    "/v1/systemone",
    "/v1/audio/transcriptions",
    "/v1/audio/speech",
    "/v1/images/generations"
];

/// The API panel: the header pair and the eight endpoint rows. The main
/// endpoint is live while the server runs; the specialist endpoints are
/// live while their sidecar stays resident.
#[must_use]
pub fn api_panel(s: &Snapshot, sc: Scale) -> impl IntoElement {
    let running = s.status.model.is_some();
    let sidecars: Vec<&str> = s.status.npu_sidecars.iter().map(String::as_str).collect();
    let live = [
        running,
        sidecar_live(&sidecars, "embedding"),
        sidecar_live(&sidecars, "rerank"),
        sidecar_live(&sidecars, "guard"),
        sidecar_live(&sidecars, "decide"),
        sidecar_live(&sidecars, "asr"),
        sidecar_live(&sidecars, "tts"),
        sidecar_live(&sidecars, "image")
    ];
    div()
        .flex()
        .flex_col()
        .gap(sc.px(3.0))
        .bg(PANEL_BG)
        .border_1()
        .border_color(PANEL_BORDER)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_baseline()
                .child(Lb::new(t_in("api.title", crate::strings::locale())))
                .child(Lb::new(t_in("api.rate", crate::strings::locale())))
        )
        .children(
            ENDPOINTS
                .iter()
                .zip(live)
                .map(|(ep, is_live)| endpoint_row(ep, is_live, sc))
        )
}

/// Whether any resident sidecar name carries the task fragment.
fn sidecar_live(sidecars: &[&str], fragment: &str) -> bool {
    sidecars
        .iter()
        .any(|name| name.to_ascii_lowercase().contains(fragment))
}

/// Keeps the tail of a journal line and drops the head: the useful part
/// of a log line is its end, so the cut takes from the front.
fn head_cut(message: &str, keep: usize) -> String {
    let count = message.chars().count();
    if count <= keep {
        return message.to_string();
    }
    let tail: String = message.chars().skip(count - keep).collect();
    format!("…{tail}")
}

/// The character budget the journal line has: the column width less the
/// padding and the widest tag, in mono character widths.
fn keep_budget(s: &Snapshot, width: Pixels, sc: Scale) -> usize {
    let char_w = f64::from(f32::from(sc.txt(12.0))) * 0.6;
    let pad = f64::from(f32::from(sc.px(f32::from(PANEL_PADDING))));
    let gap = f64::from(f32::from(sc.px(4.0)));
    let tag_chars = f64::from(
        u32::try_from(
            s.log
                .iter()
                .map(|row| row.tag.chars().count())
                .max()
                .unwrap_or(0)
        )
        .unwrap_or(u32::MAX)
    );
    let budget =
        f64::from(f32::from(width)) / char_w - (pad + pad + gap) / char_w - tag_chars - 2.0;
    format!("{budget:.0}").parse::<usize>().unwrap_or(8).max(8)
}

/// The journal panel: the header and the log lines, each with its
/// coloured tag.
#[must_use]
pub fn journal_panel(s: &Snapshot, width: Pixels, sc: Scale) -> impl IntoElement {
    let keep = keep_budget(s, width, sc);
    div()
        .flex()
        .flex_col()
        .gap(sc.px(6.0))
        .bg(PANEL_BG)
        .border_1()
        .border_color(PANEL_BORDER)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
        .overflow_hidden()
        .flex_grow(1.0)
        .child(Lb::new(t_in("log.title", crate::strings::locale())))
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .line_height(sc.px(16.0))
                .flex()
                .flex_col()
                .gap(sc.px(5.0))
                .overflow_hidden()
                .children(s.log.iter().map(|row| {
                    div()
                        .flex()
                        .flex_row()
                        .gap(sc.px(4.0))
                        .child(
                            div()
                                .text_color(row.color)
                                .whitespace_nowrap()
                                .child(SharedString::from(format!("[{}]", row.tag)))
                        )
                        .child(
                            div()
                                .flex_grow(1.0)
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(JOURNAL_TEXT)
                                .child(SharedString::from(head_cut(&row.message, keep)))
                        )
                }))
        )
}

/// The right column: updates on top, the endpoint rows in the middle,
/// and the journal filling the rest.
#[must_use]
pub fn side_column(s: &Snapshot, width: Pixels, sc: Scale) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(sc.px(f32::from(crate::theme::COLUMN_GAP)))
        .child(updates_panel(s, sc))
        .child(api_panel(s, sc))
        .child(journal_panel(s, width, sc))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_journal_keeps_the_tail_and_drops_the_head() {
        assert_eq!(super::head_cut("abcdefghij", 3), "…hij");
        assert_eq!(super::head_cut("abc", 5), "abc");
        assert_eq!(super::head_cut("ab", 2), "ab");
    }
    use super::{pending_count, update_view};
    use crate::{
        snapshot::{UpdateKind, UpdateRow},
        strings::Locale,
        theme::{AMBER, GREEN, MUTED}
    };

    fn row(kind: UpdateKind, installed: &str, latest: &str) -> UpdateRow {
        UpdateRow {
            name: "test".to_string(),
            installed: installed.to_string(),
            latest: latest.to_string(),
            kind
        }
    }

    #[test]
    fn the_pending_counter_counts_only_the_update_rows() {
        let rows = vec![
            row(UpdateKind::Update, "0.21.0", "0.23.4"),
            row(UpdateKind::Current, "1", "1"),
            row(UpdateKind::Update, "v1", "v2"),
            row(UpdateKind::Own, "свои", ""),
        ];
        assert_eq!(pending_count(&rows, |_| false), 2);
        assert_eq!(pending_count(&rows, |_| true), 0);
    }

    #[test]
    fn the_update_row_shows_the_arrow_in_amber() {
        let view = update_view(
            &row(UpdateKind::Update, "0.21.0", "0.23.4"),
            Locale::Russian,
            false
        );
        assert_eq!(view.sub, "0.21.0 → 0.23.4");
        assert_eq!(view.sub_color, AMBER);
        assert_eq!(view.btn, "Обновить");
        assert!(view.pending);
    }

    #[test]
    fn a_done_update_row_reads_green_without_the_update_click() {
        let view = update_view(
            &row(UpdateKind::Update, "0.21.0", "0.23.4"),
            Locale::Russian,
            true
        );
        assert_eq!(view.sub, "0.23.4 · актуальная");
        assert_eq!(view.sub_color, GREEN);
        assert!(!view.pending);
    }

    #[test]
    fn the_current_row_reads_green_and_the_pinned_row_muted() {
        let current = update_view(
            &row(UpdateKind::Current, "0.23.4", "0.23.4"),
            Locale::Russian,
            false
        );
        assert_eq!(current.sub, "0.23.4 · актуальная");
        assert_eq!(current.sub_color, GREEN);

        let pinned = update_view(
            &row(UpdateKind::Pinned, "0.21.0", ""),
            Locale::Russian,
            false
        );
        assert_eq!(pinned.sub, "закреплён на 0.21.0");
        assert_eq!(pinned.sub_color, MUTED);
    }
}
