// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The button side of the top bar: the hidden-panels chip and the
//! restart / run-stop lifecycle pair.

use gpui::{Div, FontWeight, ParentElement, Styled, div};
use xenon::control::Command;

use crate::{
    app::{UiHook, UiState},
    snapshot::Snapshot,
    strings::{Locale, t_in},
    theme::Theme,
    views::Scale,
    widgets::PressedButton
};

/// The chip that names the panels a narrow window drops and brings them
/// back in one click, so no region of the page hides out of sight.
pub(super) fn hidden_panels_button(
    forced: bool,
    hook: &UiHook,
    locale: Locale,
    sc: Scale,
    theme: &Theme
) -> PressedButton {
    let (label, active) = if forced {
        (t_in("topbar.forced.fit", locale), false)
    } else {
        (t_in("topbar.hidden.right", locale), true)
    };
    PressedButton::new(label, *theme)
        .active(active)
        .accent(theme.gpu)
        .on_bg(theme.toggle_on_bg)
        .on_fg(theme.text)
        .size(sc.txt(12.0))
        .weight(FontWeight::SEMIBOLD)
        .pad_x(sc.px(10.0))
        .on_click({
            let hook = hook.clone();
            move |_, _, cx| {
                hook.toggle_panels(cx);
            }
        })
}

/// The lifecycle button pair: restart, then run or stop depending on
/// whether the server carries a model.
pub(super) fn lifecycle_buttons(
    s: &Snapshot,
    ui: &UiState,
    hook: &UiHook,
    locale: Locale,
    sc: Scale
) -> Div {
    let th = s.theme;
    let running = s.status.model.is_some();
    let active = s
        .fleet
        .iter()
        .find(|model| model.active)
        .map(|model| model.name.clone());
    let run_stop = if running {
        PressedButton::new(t_in("action.stop", locale), th)
            .size(sc.txt(14.0))
            .weight(FontWeight::BOLD)
            .pad_x(sc.px(18.0))
            .disabled(ui.busy)
            .on_click({
                let hook = hook.clone();
                move |_, _, cx| {
                    hook.run(Command::Stop, cx);
                }
            })
    } else {
        PressedButton::new(t_in("action.run", locale), th)
            .active(true)
            .accent(th.gpu)
            .on_bg(th.gpu)
            .on_fg(th.page_bg)
            .size(sc.txt(14.0))
            .weight(FontWeight::BOLD)
            .pad_x(sc.px(18.0))
            .disabled(ui.busy)
            .on_click({
                let hook = hook.clone();
                move |_, _, cx| {
                    hook.run(Command::Serve(active.clone()), cx);
                }
            })
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(sc.px(8.0))
        .child(
            PressedButton::new(t_in("action.restart", locale), th)
                .size(sc.txt(14.0))
                .weight(FontWeight::SEMIBOLD)
                .pad_x(sc.px(16.0))
                .disabled(ui.busy)
                .on_click({
                    let hook = hook.clone();
                    move |_, _, cx| {
                        hook.run(Command::Restart, cx);
                    }
                })
        )
        .child(run_stop)
}
