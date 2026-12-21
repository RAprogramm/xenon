// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The big model cards: their view data, the card view itself, and the
//! grid the panel lays them out in.

use gpui::{Div, FontWeight, InteractiveElement, ParentElement, SharedString, Styled, div, font};
use xenon::{fleet::FleetModel, model_catalog};

use crate::{
    app::{UiHook, UiState},
    strings::{Locale, t_in},
    theme::{CONTROL_RADIUS, MODEL_CARD_MIN_HEIGHT, MONO_FONT, Theme},
    views::Scale,
    widgets::fmt
};

/// One big model card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelCard {
    /// The human-readable name.
    pub name:  String,
    /// The catalog key a click switches to.
    pub key:   String,
    /// The spec line: the weights size, plus the preview marker for a
    /// user-supplied checkpoint.
    pub sub:   String,
    /// The speed line: the measured tok/s while the card is active, the
    /// «no data» text otherwise.
    pub speed: String,
    /// Whether the running server serves this model.
    pub on:    bool
}

/// The big model cards in catalog order, each with its weights size and
/// speed line.
#[must_use]
pub fn model_cards(fleet: &[FleetModel], decode: Option<f64>, locale: Locale) -> Vec<ModelCard> {
    fleet
        .iter()
        .filter(|model| model.device == model_catalog::Device::Gpu)
        .map(|model| {
            let entry = model_catalog::info(&model.name);
            let mut sub = entry.map_or_else(String::new, |info| {
                format!("{} {}", fmt(info.gib, 1), t_in("unit.gib", locale))
            });
            if entry.is_some_and(model_catalog::ModelEntry::is_custom) {
                sub = format!("{sub} · {}", t_in("model.preview", locale));
            }
            let speed = if model.active {
                decode.map_or_else(
                    || t_in("model.speed.none", locale),
                    |v| format!("{} {}", fmt(v, 0), t_in("unit.tok_s", locale))
                )
            } else {
                t_in("model.speed.none", locale)
            };
            ModelCard {
                name: model.label.clone(),
                key: model.name.clone(),
                sub,
                speed,
                on: model.active
            }
        })
        .collect()
}

/// One model card: the name over the spec line over the speed pushed to
/// the bottom. The active card takes the orange treatment, the card a
/// running switch heads for takes the amber ring. Every card grows to an
/// equal share of the grid width and switches the server on click.
fn card_view(card: &ModelCard, ringing: bool, hook: &UiHook, sc: Scale, theme: &Theme) -> Div {
    let (border, bg, speed_color) = if ringing {
        (theme.amber, theme.model_on_bg, theme.gpu)
    } else if card.on {
        (theme.gpu, theme.model_on_bg, theme.gpu)
    } else {
        (theme.border_btn, theme.panel_bg, theme.muted)
    };
    let key = card.key.clone();
    let mut card = div()
        .flex()
        .flex_col()
        .justify_between()
        .gap(sc.px(3.0))
        .min_h(sc.px(f32::from(MODEL_CARD_MIN_HEIGHT)))
        .px(sc.px(10.0))
        .py(sc.px(8.0))
        .rounded(sc.px(f32::from(CONTROL_RADIUS)))
        .border_1()
        .border_color(border)
        .bg(bg)
        .items_start()
        .flex_grow(1.0)
        .overflow_hidden()
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text)
                .child(SharedString::from(card.name.clone()))
        )
        .child(
            div()
                .text_size(sc.txt(12.0))
                .text_color(theme.muted)
                .child(SharedString::from(card.sub.clone()))
        )
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .text_color(speed_color)
                .child(SharedString::from(card.speed.clone()))
        );
    let hook = hook.clone();
    card.interactivity().on_click(move |_, _, cx| {
        hook.switch_model(key.clone(), cx);
    });
    card
}

/// The grid of model cards: the card a running switch heads for rings
/// amber while the switch runs.
pub(super) fn card_grid(
    cards: &[ModelCard],
    ui: &UiState,
    hook: &UiHook,
    sc: Scale,
    theme: &Theme
) -> Div {
    div()
        .flex()
        .flex_row()
        .gap(sc.px(8.0))
        .children(cards.iter().map(|card| {
            let ringing = ui.busy
                && ui
                    .pending_switch
                    .as_deref()
                    .is_some_and(|key| key == card.key);
            card_view(card, ringing, hook, sc, theme)
        }))
}

#[cfg(test)]
mod tests {
    use xenon::{
        fleet::{FleetModel, FleetState},
        model_catalog::Device
    };

    use super::model_cards;
    use crate::strings::Locale;

    fn fleet() -> Vec<FleetModel> {
        vec![
            FleetModel {
                name:   "qwen3.8".to_string(),
                label:  "Qwen3.8-Flash-Next".to_string(),
                tasks:  vec![],
                device: Device::Gpu,
                state:  FleetState::Running,
                active: true
            },
            FleetModel {
                name:   "flint".to_string(),
                label:  "Flint".to_string(),
                tasks:  vec![],
                device: Device::Gpu,
                state:  FleetState::Missing,
                active: false
            },
            FleetModel {
                name:   "qwen3-asr-0.6b".to_string(),
                label:  "qwen3-asr-0.6b".to_string(),
                tasks:  vec![],
                device: Device::Npu,
                state:  FleetState::Installed,
                active: false
            },
        ]
    }

    #[test]
    fn the_cards_show_the_size_and_the_speed_only_when_active() {
        let cards = model_cards(&fleet(), Some(70.0), Locale::Russian);
        assert_eq!(cards.len(), 2);
        assert!(cards[0].sub.contains("62,1"));
        assert!(cards[0].speed.contains("70"));
        assert!(!cards[1].on);
        assert!(cards[1].speed.contains("нет данных"));
        assert!(cards[1].sub.contains("preview"));
    }
}
