// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The confirmation strip: the config changes the user queued, the
//! effect the batch has, and the buttons that answer it.

use gpui::{Div, FontWeight, ParentElement, SharedString, Styled, div, font, px};

use crate::{
    app::{UiHook, UiState},
    strings::t_in,
    theme::{MONO_FONT, PANEL_RADIUS, Theme},
    views::Scale,
    widgets::PressedButton
};

/// The confirmation strip over the queued config changes, `None` while
/// the queue is empty.
#[must_use]
pub fn confirm_strip(ui: &UiState, hook: &UiHook, sc: Scale, theme: &Theme) -> Option<Div> {
    if ui.pending_changes.is_empty() {
        return None;
    }
    let locale = crate::strings::locale();
    let busy = ui.busy;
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
            .children(ui.pending_changes.iter().map(|change| {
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
                    .id("confirm-cancel")
                    .size(sc.txt(12.0))
                    .pad_x(sc.px(12.0))
                    .disabled(busy)
                    .on_click({
                        let hook = hook.clone();
                        move |_, _, cx| hook.cancel_changes(cx)
                    })
            )
            .child(
                PressedButton::new(t_in("confirm.apply", locale), *theme)
                    .id("confirm-apply")
                    .size(sc.txt(12.0))
                    .pad_x(sc.px(12.0))
                    .accent(theme.amber)
                    .disabled(busy)
                    .on_click({
                        let hook = hook.clone();
                        move |_, _, cx| hook.confirm_changes(cx)
                    })
            )
    )
}

#[cfg(test)]
mod tests {
    use gpui::AppContext as _;
    use tokio::sync::mpsc;

    use super::confirm_strip;
    use crate::{actions::PendingChange, app::UiHook, theme::Theme, views::Scale};

    fn sc() -> Scale {
        Scale::for_size(gpui::px(1440.0), gpui::px(900.0))
    }

    fn change(key: &str, value: &str) -> PendingChange {
        PendingChange {
            key:     key.to_string(),
            label:   format!("{key} → {value}"),
            command: xenon::control::Command::SetField {
                key:   key.to_string(),
                value: value.to_string()
            }
        }
    }

    #[gpui::test]
    fn the_strip_tracks_the_view_queue(cx: &gpui::TestAppContext) {
        let (tx, _rx) = mpsc::channel(1);
        cx.update(move |cx| {
            let view = cx.new(|_| crate::app::CenterView::new(tx));
            let hook = UiHook::new(&view);
            let theme = Theme::default();
            let absent = confirm_strip(&view.read(cx).ui.clone(), &hook, sc(), &theme);
            assert!(absent.is_none());
            hook.queue_change(change("k", "1"), cx);
            let queued = confirm_strip(&view.read(cx).ui.clone(), &hook, sc(), &theme);
            assert!(queued.is_some());
            hook.cancel_changes(cx);
            let cleared = confirm_strip(&view.read(cx).ui.clone(), &hook, sc(), &theme);
            assert!(cleared.is_none());
        });
    }
}
