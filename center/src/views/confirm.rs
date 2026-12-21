// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The confirmation strip: the config changes a click queued, the
//! effect the batch has, and the buttons that answer it.

use gpui::{Div, FontWeight, ParentElement, SharedString, Styled, div, font, px};

use crate::{
    actions,
    strings::t_in,
    theme::{MONO_FONT, PANEL_RADIUS, Theme},
    views::Scale,
    widgets::PressedButton
};

/// The confirmation strip over the queued config changes, `None` while
/// the queue is empty.
#[must_use]
pub fn confirm_strip(sc: Scale, theme: &Theme) -> Option<Div> {
    let changes = actions::pending_changes();
    if changes.is_empty() {
        return None;
    }
    let locale = crate::strings::locale();
    let busy = xenon::control::busy();
    Some(
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(sc.px(10.0))
            .bg(theme.panel_bg)
            .border_1()
            .border_color(theme.amber)
            .rounded(sc.px(f32::from(PANEL_RADIUS)))
            .px(sc.px(14.0))
            .py(sc.px(8.0))
            .child(
                div()
                    .font(font(MONO_FONT))
                    .text_size(sc.txt(12.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.amber)
                    .child(SharedString::from(t_in("confirm.title", locale)))
            )
            .children(changes.iter().map(|change| {
                div()
                    .font(font(MONO_FONT))
                    .text_size(sc.txt(12.0))
                    .text_color(theme.text)
                    .child(SharedString::from(change.label.clone()))
            }))
            .child(
                div()
                    .text_size(sc.txt(12.0))
                    .text_color(theme.muted)
                    .child(SharedString::from(t_in("confirm.effect", locale)))
            )
            .child(div().flex_grow(1.0).min_w(px(0.0)))
            .child(
                PressedButton::new(t_in("confirm.cancel", locale), *theme)
                    .size(sc.txt(12.0))
                    .pad_x(sc.px(12.0))
                    .disabled(busy)
                    .on_click(move |_, _, _| actions::clear_changes())
            )
            .child(
                PressedButton::new(t_in("confirm.apply", locale), *theme)
                    .size(sc.txt(12.0))
                    .pad_x(sc.px(12.0))
                    .accent(theme.amber)
                    .disabled(busy)
                    .on_click(move |_, _, _| actions::confirm_changes())
            )
    )
}

#[cfg(test)]
mod tests {
    use std::sync::{MutexGuard, PoisonError};

    use super::confirm_strip;
    use crate::{actions, theme::Theme, views::Scale};

    fn sc() -> Scale {
        Scale::for_size(gpui::px(1440.0), gpui::px(900.0))
    }

    #[test]
    fn the_strip_is_absent_while_no_change_waits() {
        let _lock: MutexGuard<'_, ()> =
            actions::TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        actions::clear_changes();
        assert!(confirm_strip(sc(), &Theme::live()).is_none());
    }

    #[test]
    fn the_strip_rises_with_a_queued_change_and_falls_with_cancel() {
        let _lock: MutexGuard<'_, ()> =
            actions::TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        actions::clear_changes();
        actions::queue_change(actions::PendingChange {
            key:     "k".to_string(),
            label:   "k → 1".to_string(),
            command: xenon::control::Command::SetField {
                key:   "k".to_string(),
                value: "1".to_string()
            }
        });
        assert!(confirm_strip(sc(), &Theme::live()).is_some());
        actions::clear_changes();
        assert!(confirm_strip(sc(), &Theme::live()).is_none());
    }
}