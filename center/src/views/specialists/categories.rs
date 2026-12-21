// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The category rows: their view data, the fleet grouping behind them,
//! and the row view with its endpoint hints and chips.

use std::rc::Rc;

use gpui::{Div, FontWeight, ParentElement, SharedString, Styled, div, font, px};
use xenon::{
    fleet::{FleetModel, FleetState},
    model_catalog,
    model_catalog::Task
};

use crate::{
    actions::{join_npu, split_npu},
    app::UiHook,
    strings::{Locale, t_in},
    theme::{MONO_FONT, MONO_SIZE, Theme},
    views::Scale,
    widgets::Chip
};

/// One specialist chip: the name and where the model sits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipView {
    /// The model name.
    pub name:   String,
    /// Whether the model is on disk or running.
    pub on:     bool,
    /// Whether the model is a user-supplied checkpoint.
    pub custom: bool
}

/// One category row: the label, the endpoint, and its chips.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    /// The locale label of the row.
    pub label: String,
    /// The endpoint string the row serves.
    pub ep:    String,
    /// The chips of the row's models.
    pub chips: Vec<ChipView>
}

/// The eight categories in display order, each with its locale key and
/// endpoint string.
const CATEGORIES: [(&str, &str); 8] = [
    ("cat.decision", "/v1/systemone"),
    ("cat.embedding", "/v1/embeddings"),
    ("cat.rerank", "/v1/rerank"),
    ("cat.moderation", "/v1/moderations"),
    ("cat.text", "/v1/chat"),
    ("cat.image", "/v1/chat · /messages"),
    ("cat.speech", "/v1/audio/*"),
    ("cat.ocr", "/v1/chat · /images")
];

/// The tasks each category owns, in the order [`CATEGORIES`] lists them.
const CATEGORY_TASKS: [&[Task]; 8] = [
    &[Task::Decision],
    &[Task::Embedding],
    &[Task::Rerank],
    &[Task::Moderation, Task::Guard],
    &[Task::Text],
    &[Task::Image],
    &[Task::SpeechToText, Task::TextToSpeech],
    &[Task::Ocr]
];

/// Whether a model sits on disk or runs.
pub(super) const fn loaded(state: FleetState) -> bool {
    matches!(state, FleetState::Running | FleetState::Installed)
}

/// The category a model belongs to: the first one whose tasks the model
/// serves. A model no category claims drops out of the panel.
fn category_of(model: &FleetModel) -> Option<usize> {
    CATEGORY_TASKS
        .iter()
        .position(|tasks| tasks.iter().any(|task| model.serves(*task)))
}

/// The category rows with their chips, in display order. A category
/// with no models still renders its header and empty grid.
#[must_use]
pub fn categories(fleet: &[FleetModel], locale: Locale) -> Vec<Category> {
    let npu: Vec<&FleetModel> = fleet
        .iter()
        .filter(|model| model.device == xenon::model_catalog::Device::Npu)
        .collect();
    CATEGORIES
        .iter()
        .enumerate()
        .map(|(index, (key, ep))| Category {
            label: t_in(key, locale),
            ep:    (*ep).to_string(),
            chips: npu
                .iter()
                .filter(|model| category_of(model) == Some(index))
                .map(|model| ChipView {
                    name:   model.label.clone(),
                    on:     loaded(model.state),
                    custom: model_catalog::info(&model.name)
                        .is_some_and(xenon::model_catalog::ModelEntry::is_custom)
                })
                .collect()
        })
        .collect()
}

/// Splits the endpoint hint at its separators, one endpoint per line, so
/// the middle dot never dangles at the end of a wrapped line.
fn ep_lines(ep: &str) -> Vec<String> {
    ep.split('·')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(String::from)
        .collect()
}

/// The state one chip click reads: the selection on disk, the change
/// the queue already holds, the fleet the exclusion rule checks, and
/// the click plumbing.
pub(super) struct ChipContext<'a> {
    /// The configured NPU list.
    pub current: &'a std::collections::HashSet<String>,
    /// The value the confirmation queue holds, when it holds one.
    pub pending: Option<&'a String>,
    /// The fleet the exclusion rule checks.
    pub fleet:   &'a [FleetModel],
    /// Whether a command runs and the chips stay dimmed.
    pub busy:    bool,
    /// The click plumbing.
    pub hook:    &'a UiHook
}

/// One category row: the label and endpoint beside the chip grid. The
/// label column keeps its share of the row width. Every chip builds the
/// NPU selection it asks for on the view state, so a queued change
/// builds on the last click, and asks for the repaint right away.
pub(super) fn category_row(
    category: &Category,
    chips: &ChipContext,
    sc: Scale,
    theme: &Theme
) -> Div {
    let current = chips
        .pending
        .map_or_else(|| chips.current.clone(), |value| split_npu(value));
    let fleet = chips.fleet;
    let busy = chips.busy;
    let hook = chips.hook;
    div()
        .flex()
        .flex_row()
        .gap(sc.px(10.0))
        .border_t_1()
        .border_color(theme.panel_border)
        .pt(sc.px(4.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(sc.px(1.0))
                .pt(sc.px(2.0))
                .w(sc.px(118.0))
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(sc.txt(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text)
                        .child(SharedString::from(category.label.clone()))
                )
                .children(ep_lines(&category.ep).into_iter().map(|part| {
                    div()
                        .font(font(MONO_FONT))
                        .text_size(sc.txt(12.0))
                        .text_color(theme.muted)
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .overflow_hidden()
                        .child(SharedString::from(part))
                }))
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(sc.px(4.0))
                .flex_grow(1.0)
                .min_w(px(0.0))
                .children(category.chips.chunks(3).map(|chunk| {
                    let spare = 3 - chunk.len();
                    div()
                        .flex()
                        .flex_row()
                        .gap(sc.px(4.0))
                        .children(chunk.iter().map(|chip| {
                            let (dot_color, dot_fill) = if chip.on {
                                (theme.npu, theme.npu)
                            } else {
                                (theme.dim, gpui::rgba(0x0000_0000))
                            };
                            let id = chip.name.clone();
                            let current = current.clone();
                            let fleet = fleet.to_vec();
                            let hook = hook.clone();
                            div().flex_grow(1.0).min_w(px(0.0)).child(Chip {
                                id: SharedString::from(id.clone()),
                                name: SharedString::from(chip.name.clone()),
                                dot_color,
                                dot_fill,
                                active: chip.on,
                                size: sc.txt(f32::from(MONO_SIZE)),
                                on_click: Rc::new(move |_, _, cx| {
                                    hook.update(cx, |view, cx| {
                                        let next = super::selection::exclusion_toggle(
                                            &current, &id, &fleet
                                        );
                                        view.ui.queue_npu_selection(
                                            "NPU",
                                            join_npu(&next),
                                            crate::strings::locale()
                                        );
                                        cx.notify();
                                    });
                                }),
                                theme: *theme,
                                disabled: busy
                            })
                        }))
                        .children((0..spare).map(|_| div().flex_grow(1.0).min_w(px(0.0))))
                }))
        )
}

#[cfg(test)]
mod tests {
    use xenon::{
        fleet::{FleetModel, FleetState},
        model_catalog::{Device, Task}
    };

    use super::categories;
    use crate::strings::Locale;

    fn model(name: &str, tasks: Vec<Task>, state: FleetState) -> FleetModel {
        FleetModel {
            name: name.to_string(),
            label: name.to_string(),
            tasks,
            device: Device::Npu,
            state,
            active: false
        }
    }

    fn fleet() -> Vec<FleetModel> {
        vec![
            model(
                "qwen3-asr-0.6b",
                vec![Task::SpeechToText],
                FleetState::Installed
            ),
            model(
                "qwen3-asr-1.7b",
                vec![Task::SpeechToText],
                FleetState::Missing
            ),
            model(
                "qwen3-tts-0.6b-customvoice",
                vec![Task::TextToSpeech],
                FleetState::Installed
            ),
            model(
                "qwen3-tts-1.7b-customvoice",
                vec![Task::TextToSpeech],
                FleetState::Missing
            ),
            model(
                "qwen3-embedding-0.6b",
                vec![Task::Embedding],
                FleetState::Installed
            ),
            model(
                "qwen3guard-gen-0.6b",
                vec![Task::Moderation],
                FleetState::Running
            ),
            model("qwen3.5-2b", vec![Task::Text], FleetState::Installed),
        ]
    }

    #[test]
    fn the_categories_group_the_npu_models_by_task() {
        let cats = categories(&fleet(), Locale::Russian);
        assert_eq!(cats.len(), 8);
        let speech = cats.iter().find(|c| c.label == "Речь").expect("speech row");
        assert_eq!(speech.chips.len(), 4);
        let embeddings = cats
            .iter()
            .find(|c| c.label == "Эмбеддинги")
            .expect("embeddings");
        assert_eq!(embeddings.chips.len(), 1);
        assert!(embeddings.chips[0].on);
        let moderation = cats
            .iter()
            .find(|c| c.label == "Модерация")
            .expect("moderation");
        assert!(moderation.chips[0].on);
    }

    #[test]
    fn the_endpoint_hint_splits_at_every_separator() {
        assert_eq!(
            super::ep_lines("/v1/chat · /messages"),
            vec!["/v1/chat".to_string(), "/messages".to_string()]
        );
        assert_eq!(super::ep_lines("/v1/chat"), vec!["/v1/chat".to_string()]);
        assert_eq!(super::ep_lines(" · "), Vec::<String>::new());
    }
}
