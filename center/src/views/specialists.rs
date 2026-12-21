// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The specialists panel: the NPU header with its counter, the four
//! presets, and the category rows with their chips.

use gpui::{
    FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px
};

use crate::{
    actions::{NPU_KEY, join_npu, split_npu},
    app::{UiHook, UiState},
    snapshot::Snapshot,
    strings::t_in,
    theme::{PANEL_PADDING, PANEL_RADIUS},
    views::Scale,
    widgets::{Lb, PressedButton}
};

pub mod categories;
pub mod presets;
pub mod selection;

use categories::{categories, category_row, loaded};
use presets::presets;

/// The specialists panel: the header with the loaded counter and the
/// note, the preset row, and the category rows.
#[must_use]
pub fn specialists_panel(
    s: &Snapshot,
    ui: &UiState,
    hook: &UiHook,
    sc: Scale
) -> impl IntoElement {
    let locale = crate::strings::locale();
    let th = s.theme;
    let npu: Vec<&xenon::fleet::FleetModel> = s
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
    let pending = ui.pending_value(NPU_KEY);
    let opacity = if s.status.model.is_some() { 1.0 } else { 0.45 };
    div()
        .flex()
        .flex_col()
        .gap(sc.px(8.0))
        .bg(th.panel_bg)
        .border_1()
        .border_color(th.panel_border)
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
                        .child(Lb::new(header, th.muted))
                        .child(
                            div()
                                .text_size(sc.txt(12.0))
                                .text_color(th.muted)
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
                            let names: std::collections::HashSet<String> =
                                names.iter().cloned().collect();
                            let label = label.clone();
                            let hook = hook.clone();
                            PressedButton::new(label.clone(), th)
                                .size(sc.txt(13.0))
                                .weight(FontWeight::SEMIBOLD)
                                .pad_x(sc.px(12.0))
                                .accent(th.gpu)
                                .on_bg(th.chip_on_bg)
                                .on_fg(th.text)
                                .disabled(ui.busy)
                                .on_click(move |_, _, cx| {
                                    hook.queue_npu_selection(&label, join_npu(&names), cx);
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
                .id("specialists-category-scroll")
                .overflow_y_scroll()
                .opacity(opacity)
                .children(cats.iter().map(|category| {
                    category_row(
                        category,
                        &categories::ChipContext {
                            current: &current,
                            pending: pending.as_ref(),
                            fleet: &s.fleet,
                            busy: ui.busy,
                            hook
                        },
                        sc,
                        &th
                    )
                }))
        )
}
