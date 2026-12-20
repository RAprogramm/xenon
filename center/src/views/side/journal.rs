// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The journal panel: the log lines, each cut to fit the column width
//! with its coloured tag.

use gpui::{IntoElement, ParentElement, Pixels, SharedString, Styled, div, font, px};

use crate::{
    snapshot::Snapshot,
    strings::{locale, t_in},
    theme::{MONO_FONT, PANEL_PADDING, PANEL_RADIUS},
    views::Scale,
    widgets::Lb
};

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
    let th = s.theme;
    let keep = keep_budget(s, width, sc);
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
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(th.amber)
                    .child(SharedString::from(head_cut(&message, keep)))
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
        .child(Lb::new(t_in("log.title", locale()), th.muted))
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .line_height(sc.px(16.0))
                .flex()
                .flex_col()
                .gap(sc.px(5.0))
                .overflow_hidden()
                .children(failure.into_iter().chain(s.log.iter().map(|row| {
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
                                .text_color(th.journal_text)
                                .child(SharedString::from(head_cut(&row.message, keep)))
                        )
                })))
        )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_journal_keeps_the_tail_and_drops_the_head() {
        assert_eq!(super::head_cut("abcdefghij", 3), "…hij");
        assert_eq!(super::head_cut("abc", 5), "abc");
        assert_eq!(super::head_cut("ab", 2), "ab");
    }
}
