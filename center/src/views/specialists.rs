// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The specialists panel: the NPU header with its counter, the four
//! presets, and the category rows with their chips.

use std::{collections::HashSet, rc::Rc};

use gpui::{Div, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, font, px};
use xenon::{
    fleet::{FleetModel, FleetState},
    model_catalog,
    model_catalog::Task
};

use super::Scale;
use crate::{
    actions::{self, Action, join_npu, split_npu},
    snapshot::Snapshot,
    strings::{Locale, t_in},
    theme::{
        CHIP_ON_BG, DIM, GPU, MONO_FONT, MONO_SIZE, MUTED, NPU, PANEL_BG, PANEL_BORDER,
        PANEL_PADDING, PANEL_RADIUS, TEXT
    },
    widgets::{Chip, Lb, PressedButton}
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
const fn loaded(state: FleetState) -> bool {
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

/// The largest model of one task, when the fleet carries any. The «Всё»
/// preset skips it, the way the mockup skips the heavy ASR/TTS variant.
fn largest_of(fleet: &[FleetModel], task: Task) -> Option<String> {
    fleet
        .iter()
        .filter(|model| model.serves(task))
        .max_by(|a, b| {
            let size = |model: &&FleetModel| {
                model_catalog::info(&model.name).map_or(0.0, |info| info.gib)
            };
            size(a).total_cmp(&size(b))
        })
        .map(|model| model.name.clone())
}

/// The four presets: everything off, the voice pair, the RAG stack, and
/// everything but the largest ASR/TTS variant.
#[must_use]
pub fn presets(fleet: &[FleetModel], locale: Locale) -> Vec<(String, Vec<String>)> {
    let names: Vec<String> = fleet
        .iter()
        .filter(|model| model.device == xenon::model_catalog::Device::Npu)
        .map(|model| model.name.clone())
        .collect();
    let voice: Vec<String> = names
        .iter()
        .filter(|name| {
            model_catalog::info(name).is_some_and(|info| {
                info.serves(Task::SpeechToText) || info.serves(Task::TextToSpeech)
            })
        })
        .cloned()
        .collect();
    let rag: Vec<String> = names
        .iter()
        .filter(|name| {
            model_catalog::info(name).is_some_and(|info| {
                info.serves(Task::Embedding)
                    || info.serves(Task::Rerank)
                    || info.serves(Task::Moderation)
                    || info.serves(Task::Guard)
            })
        })
        .cloned()
        .collect();
    let heaviest: HashSet<String> = [Task::SpeechToText, Task::TextToSpeech]
        .iter()
        .filter_map(|task| largest_of(fleet, *task))
        .collect();
    let all: Vec<String> = names
        .iter()
        .filter(|name| !heaviest.contains(*name))
        .cloned()
        .collect();
    vec![
        (t_in("preset.off", locale), vec![]),
        (t_in("preset.voice", locale), voice),
        (t_in("preset.rag", locale), rag),
        (t_in("preset.all", locale), all),
    ]
}

/// The selection after one chip click: turning a model off drops it;
/// turning it on also drops the other variant of the same speech task,
/// the way ASR and TTS run one at a time.
#[must_use]
pub fn exclusion_toggle<S: std::hash::BuildHasher + Clone>(
    current: &HashSet<String, S>,
    id: &str,
    fleet: &[FleetModel]
) -> HashSet<String, S> {
    let mut next = (*current).clone();
    if !next.insert(id.to_string()) {
        next.remove(id);
        return next;
    }
    let Some(model) = fleet.iter().find(|candidate| candidate.name == id) else {
        return next;
    };
    let task = if model.serves(Task::SpeechToText) {
        Some(Task::SpeechToText)
    } else if model.serves(Task::TextToSpeech) {
        Some(Task::TextToSpeech)
    } else {
        None
    };
    if let Some(task) = task {
        next.retain(|name| {
            !fleet
                .iter()
                .any(|other| other.name == *name && other.name != id && other.serves(task))
        });
    }
    next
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

/// One category row: the label and endpoint beside the chip grid. The
/// label column keeps its share of the row width. Every chip writes the
/// NPU selection it asks for when clicked.
fn category_row(
    category: &Category,
    current: &HashSet<String>,
    fleet: &[FleetModel],
    sc: Scale
) -> Div {
    div()
        .flex()
        .flex_row()
        .gap(sc.px(10.0))
        .border_t_1()
        .border_color(PANEL_BORDER)
        .pt(sc.px(4.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(sc.px(1.0))
                .pt(sc.px(2.0))
                .w(sc.px(118.0))
                .child(
                    div()
                        .text_size(sc.txt(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(TEXT)
                        .child(SharedString::from(category.label.clone()))
                )
                .children(ep_lines(&category.ep).into_iter().map(|part| {
                    div()
                        .font(font(MONO_FONT))
                        .text_size(sc.txt(12.0))
                        .text_color(MUTED)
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
                .children(category.chips.chunks(3).map(|chunk| {
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(sc.px(4.0))
                        .children(chunk.iter().map(|chip| {
                            let (dot_color, dot_fill) = if chip.on {
                                (NPU, NPU)
                            } else {
                                (DIM, gpui::rgba(0x0000_0000))
                            };
                            let id = chip.name.clone();
                            let current = current.clone();
                            let fleet = fleet.to_vec();
                            div().flex_grow(1.0).min_w(px(0.0)).child(Chip {
                                name: SharedString::from(chip.name.clone()),
                                dot_color,
                                dot_fill,
                                active: chip.on,
                                size: sc.txt(f32::from(MONO_SIZE)),
                                on_click: Rc::new(move |_, _, _| {
                                    let next = exclusion_toggle(&current, &id, &fleet);
                                    actions::run(Action::SetField {
                                        key:   "halogen_npu_models".to_string(),
                                        value: join_npu(&next)
                                    });
                                })
                            })
                        }))
                }))
        )
}

/// The specialists panel: the header with the loaded counter and the
/// note, the preset row, and the category rows.
#[must_use]
pub fn specialists_panel(s: &Snapshot, sc: Scale) -> impl IntoElement {
    let locale = crate::strings::locale();
    let npu: Vec<&FleetModel> = s
        .fleet
        .iter()
        .filter(|model| model.device == xenon::model_catalog::Device::Npu)
        .collect();
    let loaded_count = npu.iter().filter(|model| loaded(model.state)).count();
    let header = t_in("spec.header", locale)
        .replace("%n%", &loaded_count.to_string())
        .replace("%m%", &npu.len().to_string());
    let cats = categories(&s.fleet, locale);
    let presets = presets(&s.fleet, locale);
    let current = split_npu(s.config.halogen_npu_models.as_deref().unwrap_or(""));
    let opacity = if s.status.model.is_some() { 1.0 } else { 0.45 };
    div()
        .flex()
        .flex_col()
        .gap(sc.px(8.0))
        .bg(PANEL_BG)
        .border_1()
        .border_color(PANEL_BORDER)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
        .overflow_hidden()
        .flex_grow(1.0)
        .min_h(px(0.0))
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
                        .child(Lb::new(header))
                        .child(
                            div()
                                .text_size(sc.txt(12.0))
                                .text_color(MUTED)
                                .child(SharedString::from(t_in("spec.note", locale)))
                        )
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .justify_end()
                        .gap(sc.px(6.0))
                        .children(presets.iter().map(|(label, names)| {
                            let names: HashSet<String> = names.iter().cloned().collect();
                            PressedButton::new(label.clone())
                                .size(sc.txt(13.0))
                                .weight(FontWeight::SEMIBOLD)
                                .pad_x(sc.px(12.0))
                                .accent(GPU)
                                .on_bg(CHIP_ON_BG)
                                .on_fg(TEXT)
                                .on_click(move |_, _, _| {
                                    actions::run(Action::SetField {
                                        key:   "halogen_npu_models".to_string(),
                                        value: join_npu(&names)
                                    });
                                })
                        }))
                )
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(sc.px(4.0))
                .flex_grow(1.0)
                .min_h(px(0.0))
                .overflow_hidden()
                .opacity(opacity)
                .children(
                    cats.iter()
                        .map(|category| category_row(category, &current, &s.fleet, sc))
                )
        )
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use xenon::{
        fleet::{FleetModel, FleetState},
        model_catalog::{Device, Task}
    };

    use super::{categories, exclusion_toggle, presets};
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
    fn the_presets_split_voice_rag_and_everything_but_the_heaviest() {
        let presets = presets(&fleet(), Locale::Russian);
        assert_eq!(presets[0].1.len(), 0);
        assert_eq!(presets[1].0, "Голос");
        assert_eq!(presets[1].1.len(), 4);
        assert_eq!(presets[2].0, "RAG");
        assert_eq!(presets[2].1.len(), 2);
        let all = &presets[3].1;
        assert!(!all.contains(&"qwen3-asr-1.7b".to_string()));
        assert!(!all.contains(&"qwen3-tts-1.7b-customvoice".to_string()));
        assert!(all.contains(&"qwen3-asr-0.6b".to_string()));
    }

    #[test]
    fn selecting_an_asr_model_drops_the_other_asr_variant() {
        let fleet = fleet();
        let current: HashSet<String> = HashSet::from(["qwen3-tts-0.6b-customvoice".to_string()]);
        let next = exclusion_toggle(&current, "qwen3-asr-0.6b", &fleet);
        assert!(next.contains("qwen3-asr-0.6b"));
        assert!(next.contains("qwen3-tts-0.6b-customvoice"));
        let both = exclusion_toggle(&next, "qwen3-asr-1.7b", &fleet);
        assert!(both.contains("qwen3-asr-1.7b"));
        assert!(!both.contains("qwen3-asr-0.6b"));
    }

    #[test]
    fn clicking_a_loaded_chip_turns_it_off() {
        let fleet = fleet();
        let current: HashSet<String> = HashSet::from(["qwen3-embedding-0.6b".to_string()]);
        let next = exclusion_toggle(&current, "qwen3-embedding-0.6b", &fleet);
        assert!(next.is_empty());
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
