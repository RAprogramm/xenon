// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The main model panel: the header, the KV presets, the three toggles,
//! and the grid of big model cards.

use gpui::{
    Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div,
    font
};
use xenon::{fleet::FleetModel, model_catalog};

use super::{Scale, topbar::fmt};
use crate::{
    actions::{self, Action},
    snapshot::Snapshot,
    strings::{Locale, t_in},
    theme::{
        AMBER, BORDER_BTN, CONTROL_RADIUS, GPU, KV_ON_BG, KV_ON_FG, MODEL_CARD_MIN_HEIGHT,
        MODEL_ON_BG, MONO_FONT, MUTED, PANEL_BG, PANEL_BORDER, PANEL_PADDING, PANEL_RADIUS, TEXT,
        TOGGLE_ON_BG
    },
    widgets::{Lb, PressedButton}
};

/// The KV pool sizes the presets offer, in positions.
const KV_SIZES: [(u64, &str); 3] = [(262_144, "256K"), (524_288, "512K"), (1_048_576, "1M")];

/// One KV preset button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KvOption {
    /// The button label, `KV 256K` and friends.
    pub label:     String,
    /// The pool size the button writes.
    pub positions: u64,
    /// Whether the server currently runs at this size.
    pub on:        bool
}

/// The KV presets: one per pool size, the active one marked.
#[must_use]
pub fn kv_options(active: Option<u64>) -> Vec<KvOption> {
    KV_SIZES
        .iter()
        .map(|(positions, short)| KvOption {
            label:     format!("KV {short}"),
            positions: *positions,
            on:        active == Some(*positions)
        })
        .collect()
}

/// One engine toggle: the label, whether it reads on, and the config
/// key a click writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toggle {
    /// The label with its ● / ○ prefix.
    pub label: String,
    /// Whether the toggle reads on.
    pub on:    bool,
    /// The config key the click writes.
    pub key:   &'static str
}

/// The prefix a toggle label carries in each state.
const fn mark(on: bool) -> &'static str {
    if on { "● " } else { "○ " }
}

/// The three engine toggles: thinking, the vision tower, and the prompt
/// cache, each read from the config.
#[must_use]
pub fn toggles(config: &xenon::config::Config, locale: Locale) -> Vec<Toggle> {
    let thinking = config.halogen_enable_thinking == Some(true);
    let vision = config.halogen_vision_tower == Some(true);
    let cache = config.halogen_cache_lead == Some(true);
    vec![
        Toggle {
            label: format!("{}{}", mark(thinking), t_in("tog.thinking", locale)),
            on:    thinking,
            key:   "halogen_enable_thinking"
        },
        Toggle {
            label: format!("{}{}", mark(vision), t_in("tog.vision", locale)),
            on:    vision,
            key:   "halogen_vision_tower"
        },
        Toggle {
            label: format!("{}{}", mark(cache), t_in("tog.cache", locale)),
            on:    cache,
            key:   "halogen_cache_lead"
        },
    ]
}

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
fn card_view(card: &ModelCard, ringing: bool, sc: Scale) -> Div {
    let (border, bg, speed_color) = if ringing {
        (AMBER, MODEL_ON_BG, GPU)
    } else if card.on {
        (GPU, MODEL_ON_BG, GPU)
    } else {
        (BORDER_BTN, PANEL_BG, MUTED)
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
                .text_color(TEXT)
                .child(SharedString::from(card.name.clone()))
        )
        .child(
            div()
                .text_size(sc.txt(12.0))
                .text_color(MUTED)
                .child(SharedString::from(card.sub.clone()))
        )
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .text_color(speed_color)
                .child(SharedString::from(card.speed.clone()))
        );
    card.interactivity().on_click(move |_, _, _| {
        actions::run(Action::Switch(Some(key.clone())));
    });
    card
}

/// The main model panel: the header row with the KV presets and the
/// toggles, then the grid of model cards.
#[must_use]
pub fn models_panel(s: &Snapshot, sc: Scale) -> impl IntoElement {
    let locale = crate::strings::locale();
    let kv_active = s
        .status
        .kv_pool_positions
        .or(s.config.halogen_kv_pool_positions);
    let subtitle = t_in("models.sub", locale).replace("%port%", &s.status.port.to_string());
    let kv = kv_options(kv_active);
    let engine = toggles(&s.config, locale);
    let cards = model_cards(&s.fleet, s.kpis.decode, locale);
    div()
        .flex()
        .flex_col()
        .gap(sc.px(10.0))
        .flex_none()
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
                .items_center()
                .justify_between()
                .gap(sc.px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(sc.px(1.0))
                        .child(Lb::new(t_in("models.header", locale)))
                        .child(
                            div()
                                .font(font(MONO_FONT))
                                .text_size(sc.txt(12.0))
                                .text_color(MUTED)
                                .child(SharedString::from(subtitle))
                        )
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .justify_end()
                        .gap(sc.px(6.0))
                        .children(kv.iter().map(|option| {
                            let positions = option.positions;
                            PressedButton::new(option.label.clone())
                                .family(MONO_FONT)
                                .size(sc.txt(12.0))
                                .weight(FontWeight::BOLD)
                                .pad_x(sc.px(10.0))
                                .active(option.on)
                                .accent(KV_ON_FG)
                                .on_bg(KV_ON_BG)
                                .on_fg(KV_ON_FG)
                                .on_click(move |_, _, _| {
                                    actions::run(Action::SetField {
                                        key:   "halogen_kv_pool_positions".to_string(),
                                        value: positions.to_string()
                                    });
                                })
                        }))
                        .child(div().w(sc.px(1.0)).h(sc.px(28.0)).bg(PANEL_BORDER))
                        .children(engine.iter().map(|toggle| {
                            let key = toggle.key.to_string();
                            let on = toggle.on;
                            PressedButton::new(toggle.label.clone())
                                .size(sc.txt(12.0))
                                .weight(FontWeight::SEMIBOLD)
                                .pad_x(sc.px(10.0))
                                .active(toggle.on)
                                .accent(TEXT)
                                .on_bg(TOGGLE_ON_BG)
                                .on_fg(TEXT)
                                .on_click(move |_, _, _| {
                                    actions::run(Action::SetField {
                                        key:   key.clone(),
                                        value: (!on).to_string()
                                    });
                                })
                        }))
                )
        )
        .child({
            let busy = actions::busy();
            let target = actions::busy_target();
            div()
                .flex()
                .flex_row()
                .gap(sc.px(8.0))
                .children(cards.iter().map(|card| {
                    let ringing = busy && target.as_deref().is_some_and(|key| key == card.key);
                    card_view(card, ringing, sc)
                }))
        })
}

#[cfg(test)]
mod tests {
    use xenon::{
        config::Config,
        fleet::{FleetModel, FleetState},
        model_catalog::Device
    };

    use super::{kv_options, model_cards, toggles};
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
    fn the_kv_presets_mark_the_active_size() {
        let options = kv_options(Some(524_288));
        assert_eq!(options.len(), 3);
        assert!(!options[0].on);
        assert!(options[1].on);
        assert!(!options[2].on);
        assert_eq!(options[1].positions, 524_288);
    }

    #[test]
    fn the_toggles_read_the_config_and_carry_the_state_mark() {
        let config = Config {
            halogen_enable_thinking: Some(true),
            halogen_vision_tower: Some(false),
            ..Config::default()
        };
        let list = toggles(&config, Locale::Russian);
        assert_eq!(list[0].label, "● Thinking");
        assert!(list[0].on);
        assert_eq!(list[1].label, "○ Vision");
        assert!(!list[1].on);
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
