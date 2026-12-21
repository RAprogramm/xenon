// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The updates panel: the row view data, the row itself, and the panel
//! with its pending counter and footnote.

use gpui::{
    Div, FontWeight, IntoElement, ParentElement, Rgba, SharedString, Styled, div, font, px
};

use crate::{
    app::{UiHook, UiState},
    snapshot::{Snapshot, UpdateKind, UpdateRow},
    strings::{Locale, t_in},
    theme::{MONO_FONT, PANEL_PADDING, PANEL_RADIUS, Theme},
    views::Scale,
    widgets::{Lb, PressedButton}
};

/// The command a row's update button copies: applying stays a CLI
/// action, so the window hands it over instead of pretending.
const UPGRADE_COMMAND: &str = "xenon upgrade";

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

/// The rendered form of one update row.
///
/// A row the user already copied keeps its arrow — nothing is applied
/// until the status really answers «current» — but its button reads as
/// copied and stops taking clicks, so the counter stays truthful.
#[must_use]
pub fn update_view(row: &UpdateRow, locale: Locale, copied: bool, theme: &Theme) -> UpdateView {
    match row.kind {
        UpdateKind::Update if copied => UpdateView {
            sub:       format!("{} → {}", row.installed, row.latest),
            sub_color: theme.amber,
            btn:       t_in("upd.btn.copied", locale),
            pending:   false
        },
        UpdateKind::Update => UpdateView {
            sub:       format!("{} → {}", row.installed, row.latest),
            sub_color: theme.amber,
            btn:       t_in("upd.btn.update", locale),
            pending:   true
        },
        UpdateKind::Current => UpdateView {
            sub:       format!("{} · {}", row.latest, t_in("version.current", locale)),
            sub_color: theme.green,
            btn:       t_in("upd.btn.current", locale),
            pending:   false
        },
        UpdateKind::Pinned => UpdateView {
            sub:       t_in("upd.pinned", locale).replace("%v%", &row.installed),
            sub_color: theme.muted,
            btn:       t_in("upd.btn.pinned", locale),
            pending:   false
        },
        UpdateKind::Own => UpdateView {
            sub:       t_in("upd.own", locale),
            sub_color: theme.muted,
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
fn update_row_view(view: &UpdateView, name: &str, hook: &UiHook, sc: Scale, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(sc.px(8.0))
        .border_t_1()
        .border_color(theme.border_soft)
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
                        .text_color(theme.text)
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
        .child(div().w(sc.px(92.0)).flex_none().child({
            let mut button = PressedButton::new(view.btn.clone(), *theme)
                .id(format!("update-{name}"))
                .size(sc.txt(13.0))
                .weight(FontWeight::BOLD)
                .pad_x(sc.px(10.0))
                .on_bg(theme.panel_bg)
                .on_fg(theme.muted)
                .accent(theme.border_btn);
            if view.pending {
                let id = name.to_string();
                let hook = hook.clone();
                button = button.on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                        UPGRADE_COMMAND.to_string()
                    ));
                    hook.mark_update_done(&id, cx);
                });
            }
            button
        }))
}

/// The updates panel: the header with its counter, the rows, and the
/// footnote.
#[must_use]
pub fn updates_panel(s: &Snapshot, ui: &UiState, hook: &UiHook, sc: Scale) -> impl IntoElement {
    let locale = crate::strings::locale();
    let th = s.theme;
    let done = |name: &str| ui.update_done(name);
    let pending = pending_count(&s.updates, done);
    let (count_text, count_color) = if pending > 0 {
        (
            t_in("upd.pending", locale).replace("%n%", &pending.to_string()),
            th.amber
        )
    } else {
        (t_in("upd.all", locale), th.green)
    };
    let rows: Vec<(String, UpdateView)> = s
        .updates
        .iter()
        .map(|row| {
            (
                row.name.clone(),
                update_view(row, locale, done(&row.name), &th)
            )
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(sc.px(4.0))
        .bg(th.panel_bg)
        .border_1()
        .border_color(th.panel_border)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_baseline()
                .child(Lb::new(t_in("upd.title", locale), th.muted))
                .child(
                    div()
                        .text_size(sc.txt(12.0))
                        .text_color(count_color)
                        .child(SharedString::from(count_text))
                )
        )
        .children(
            rows.iter()
                .map(|(name, view)| update_row_view(view, name, hook, sc, &th))
        )
        .child(
            div()
                .text_size(sc.txt(12.0))
                .line_height(sc.px(16.0))
                .text_color(th.muted)
                .child(SharedString::from(t_in("upd.footnote", locale)))
        )
}

#[cfg(test)]
mod tests {
    use super::{pending_count, update_view};
    use crate::{
        snapshot::{UpdateKind, UpdateRow},
        strings::Locale,
        theme::{AMBER, GREEN, MUTED, Theme}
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
            false,
            &Theme::default()
        );
        assert_eq!(view.sub, "0.21.0 → 0.23.4");
        assert_eq!(view.sub_color, AMBER);
        assert_eq!(view.btn, "Обновить");
        assert!(view.pending);
    }

    #[test]
    fn a_copied_update_row_keeps_its_arrow_and_stops_counting() {
        let view = update_view(
            &row(UpdateKind::Update, "0.21.0", "0.23.4"),
            Locale::Russian,
            true,
            &Theme::default()
        );
        assert_eq!(view.sub, "0.21.0 → 0.23.4");
        assert_eq!(view.sub_color, AMBER);
        assert_eq!(view.btn, "Скопировано");
        assert!(!view.pending);
    }

    #[test]
    fn the_current_row_reads_green_and_the_pinned_row_muted() {
        let current = update_view(
            &row(UpdateKind::Current, "0.23.4", "0.23.4"),
            Locale::Russian,
            false,
            &Theme::default()
        );
        assert_eq!(current.sub, "0.23.4 · актуальная");
        assert_eq!(current.sub_color, GREEN);
        let pinned = update_view(
            &row(UpdateKind::Pinned, "0.21.0", ""),
            Locale::Russian,
            false,
            &Theme::default()
        );
        assert_eq!(pinned.sub, "закреплён на 0.21.0");
        assert_eq!(pinned.sub_color, MUTED);
    }
}
