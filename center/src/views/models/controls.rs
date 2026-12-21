// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The control cluster of the model header: the KV preset buttons and
//! the engine toggle buttons.

use gpui::{Div, FontWeight, ParentElement, Styled, div};

use crate::{
    actions::PendingChange,
    app::{UiHook, UiState},
    strings::{Locale, t_in},
    theme::{MONO_FONT, Theme},
    views::Scale,
    widgets::PressedButton
};

/// The KV pool sizes the presets offer, in positions.
const KV_SIZES: [(u64, &str); 3] = [(262_144, "256K"), (524_288, "512K"), (1_048_576, "1M")];

/// One KV preset button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KvOption {
    /// The button label, `KV 256K` and friends.
    pub label:     String,
    /// The short pool name the pending line names, `256K`.
    pub short:     &'static str,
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
            label: format!("KV {short}"),
            short,
            positions: *positions,
            on: active == Some(*positions)
        })
        .collect()
}

/// One engine toggle: the label, whether it reads on, and the config
/// key a click writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toggle {
    /// The label with its ● / ○ prefix.
    pub label: String,
    /// The plain name the pending line names.
    pub name:  String,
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
            name:  t_in("tog.thinking", locale),
            on:    thinking,
            key:   "halogen_enable_thinking"
        },
        Toggle {
            label: format!("{}{}", mark(vision), t_in("tog.vision", locale)),
            name:  t_in("tog.vision", locale),
            on:    vision,
            key:   "halogen_vision_tower"
        },
        Toggle {
            label: format!("{}{}", mark(cache), t_in("tog.cache", locale)),
            name:  t_in("tog.cache", locale),
            on:    cache,
            key:   "halogen_cache_lead"
        },
    ]
}

/// One KV preset button: queues the pool size it names for the
/// confirmation strip.
fn kv_button(
    option: &KvOption,
    busy: bool,
    hook: &UiHook,
    sc: Scale,
    theme: &Theme
) -> PressedButton {
    let positions = option.positions;
    let short = option.short;
    PressedButton::new(option.label.clone(), *theme)
        .family(MONO_FONT)
        .size(sc.txt(12.0))
        .weight(FontWeight::BOLD)
        .pad_x(sc.px(10.0))
        .active(option.on)
        .accent(theme.kv_on_fg)
        .on_bg(theme.kv_on_bg)
        .on_fg(theme.kv_on_fg)
        .disabled(busy)
        .on_click({
            let hook = hook.clone();
            move |_, _, cx| {
                hook.queue_change(
                    PendingChange {
                        key:     "halogen_kv_pool_positions".to_string(),
                        label:   format!("KV pool → {short}"),
                        command: xenon::control::Command::SetField {
                            key:   "halogen_kv_pool_positions".to_string(),
                            value: positions.to_string()
                        }
                    },
                    cx
                );
            }
        })
}

/// One engine toggle button: queues the config key it carries, flipped,
/// for the confirmation strip.
fn toggle_button(
    toggle: &Toggle,
    busy: bool,
    hook: &UiHook,
    sc: Scale,
    theme: &Theme
) -> PressedButton {
    let key = toggle.key.to_string();
    let name = toggle.name.clone();
    let on = toggle.on;
    PressedButton::new(toggle.label.clone(), *theme)
        .size(sc.txt(12.0))
        .weight(FontWeight::SEMIBOLD)
        .pad_x(sc.px(10.0))
        .active(toggle.on)
        .accent(theme.text)
        .on_bg(theme.toggle_on_bg)
        .on_fg(theme.text)
        .disabled(busy)
        .on_click({
            let hook = hook.clone();
            move |_, _, cx| {
                let next = !on;
                let word = t_in(
                    if next { "confirm.on" } else { "confirm.off" },
                    crate::strings::locale()
                );
                hook.queue_change(
                    PendingChange {
                        key:     key.clone(),
                        label:   format!("{name} → {word}"),
                        command: xenon::control::Command::SetField {
                            key:   key.clone(),
                            value: next.to_string()
                        }
                    },
                    cx
                );
            }
        })
}

/// The control cluster of the header: the KV presets, a hairline
/// divider, and the engine toggles wrapped as one group so a narrow
/// panel moves the whole group to the next line instead of splitting it.
pub(super) fn control_row(
    kv: &[KvOption],
    engine: &[Toggle],
    ui: &UiState,
    hook: &UiHook,
    sc: Scale,
    theme: &Theme
) -> Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .justify_end()
        .gap(sc.px(6.0))
        .children(
            kv.iter()
                .map(|option| kv_button(option, ui.busy, hook, sc, theme))
        )
        .child(div().w(sc.px(1.0)).h(sc.px(28.0)).bg(theme.panel_border))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .justify_end()
                .gap(sc.px(6.0))
                .children(
                    engine
                        .iter()
                        .map(|toggle| toggle_button(toggle, ui.busy, hook, sc, theme))
                )
        )
}

#[cfg(test)]
mod tests {
    use xenon::config::Config;

    use super::{kv_options, toggles};
    use crate::strings::Locale;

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
}
