// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The journal panel: whole log lines, each with its coloured tag,
//! copyable one line at a time or all at once.

use gpui::{
    ClipboardItem, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, font, px
};

use crate::{
    snapshot::{LogRow, Snapshot},
    strings::{locale, t_in},
    theme::{MONO_FONT, PANEL_PADDING, PANEL_RADIUS},
    views::Scale,
    widgets::{Lb, PressedButton}
};

/// The text one journal line copies: the tag in front when the line
/// carries one.
fn copy_text(row: &LogRow) -> String {
    if row.tag.is_empty() {
        row.message.clone()
    } else {
        format!("[{}] {}", row.tag, row.message)
    }
}

/// The text the header copies: every journal line, one per line.
fn copy_all_text(rows: &[LogRow]) -> String {
    rows.iter().map(copy_text).collect::<Vec<_>>().join("\n")
}

/// The journal panel: the header with its copy-all button, and the log
/// lines whole and wrapped, each clicking to copy itself.
#[must_use]
pub fn journal_panel(s: &Snapshot, sc: Scale) -> impl IntoElement {
    let th = s.theme;
    let all_text = copy_all_text(&s.log);
    let failure = xenon::control::last_error().map(|message| {
        div()
            .flex()
            .flex_row()
            .gap(sc.px(4.0))
            .child(
                div()
                    .text_color(th.amber)
                    .whitespace_nowrap()
                    .child(SharedString::from("[control]"))
            )
            .child(
                div()
                    .flex_grow(1.0)
                    .min_w(px(0.0))
                    .text_color(th.amber)
                    .child(SharedString::from(message))
            )
    });
    div()
        .flex()
        .flex_col()
        .gap(sc.px(6.0))
        .bg(th.panel_bg)
        .border_1()
        .border_color(th.panel_border)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
        .overflow_hidden()
        .flex_grow(1.0)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(Lb::new(t_in("log.title", locale()), th.muted))
                .child(
                    PressedButton::new(t_in("log.copy", locale()), th)
                        .id("journal-copy")
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(all_text.clone()));
                        })
                )
        )
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .line_height(sc.px(16.0))
                .flex()
                .flex_col()
                .gap(sc.px(5.0))
                .w_full()
                .flex_grow(1.0)
                .min_h(px(0.0))
                .id("journal-lines")
                .overflow_y_scroll()
                .children(failure.into_iter().chain(s.log.iter().map(|row| {
                    let text = copy_text(row);
                    let mut line = div()
                        .flex()
                        .flex_row()
                        .gap(sc.px(4.0))
                        .cursor_pointer();
                    line.interactivity().on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    });
                    if !row.tag.is_empty() {
                        line = line.child(
                            div()
                                .text_color(row.color)
                                .whitespace_nowrap()
                                .child(SharedString::from(format!("[{}]", row.tag)))
                        );
                    }
                    line.child(
                        div()
                            .flex_grow(1.0)
                            .min_w(px(0.0))
                            .text_color(th.journal_text)
                            .child(SharedString::from(row.message.clone()))
                    )
                })))
        )
}

#[cfg(test)]
mod tests {
    use super::{copy_all_text, copy_text};
    use crate::{snapshot::LogRow, theme::Theme};

    fn row(tag: &str, message: &str) -> LogRow {
        LogRow {
            tag:     tag.to_string(),
            message: message.to_string(),
            color:   Theme::default().journal_text
        }
    }

    #[test]
    fn a_line_copies_with_its_tag_and_a_bare_line_copies_bare() {
        assert_eq!(copy_text(&row("kv", "pool compacted")), "[kv] pool compacted");
        assert_eq!(copy_text(&row("", "weights loaded")), "weights loaded");
    }

    #[test]
    fn the_header_copies_every_line_one_per_line() {
        let rows = [row("kv", "one"), row("", "two")];
        assert_eq!(copy_all_text(&rows), "[kv] one\ntwo");
    }
}