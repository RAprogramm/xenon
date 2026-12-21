// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The main model panel: the header, the KV presets, the three toggles,
//! and the grid of big model cards.

use gpui::{IntoElement, ParentElement, SharedString, Styled, div, font};

use crate::{
    app::{UiHook, UiState},
    snapshot::Snapshot,
    strings::t_in,
    theme::{MONO_FONT, PANEL_PADDING, PANEL_RADIUS},
    views::{Scale, topbar::fmt},
    widgets::Lb
};

pub mod card;
pub mod controls;

use card::card_grid;
pub use card::{ModelCard, model_cards};
use controls::control_row;
pub use controls::{KvOption, Toggle, kv_options, toggles};

/// The main model panel: the header row with the KV presets and the
/// toggles, then the grid of model cards.
#[must_use]
pub fn models_panel(s: &Snapshot, ui: &UiState, hook: &UiHook, sc: Scale) -> impl IntoElement {
    let locale = crate::strings::locale();
    let th = s.theme;
    let kv_active = s
        .status
        .kv_pool_positions
        .or(s.config.halogen_kv_pool_positions);
    let mut subtitle = t_in("models.sub", locale).replace("%port%", &s.status.port.to_string());
    if let Some(gib) = s
        .machine
        .gpu
        .as_ref()
        .filter(|gpu| gpu.gtt_total > 0)
        .map(|gpu| gpu.gtt_total / (1024 * 1024 * 1024))
    {
        let gib = fmt(f64::from(u32::try_from(gib).unwrap_or(u32::MAX)), 0);
        subtitle = t_in("models.unified", locale).replace("%gib%", &gib) + " · " + &subtitle;
    }
    let kv = kv_options(kv_active);
    let engine = toggles(&s.config, locale);
    let cards = model_cards(&s.fleet, s.kpis.decode, locale);
    div()
        .flex()
        .flex_col()
        .gap(sc.px(10.0))
        .flex_none()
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
                .items_center()
                .justify_between()
                .gap(sc.px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(sc.px(1.0))
                        .child(Lb::new(t_in("models.header", locale), th.muted))
                        .child(
                            div()
                                .font(font(MONO_FONT))
                                .text_size(sc.txt(12.0))
                                .text_color(th.muted)
                                .child(SharedString::from(subtitle))
                        )
                )
                .child(control_row(&kv, &engine, ui, hook, sc, &th))
        )
        .child(card_grid(&cards, ui, hook, sc, &th))
}
