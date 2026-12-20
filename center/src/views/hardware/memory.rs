// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The memory panel: the banner state, the legend, and the panel with
//! its segment bar.

use gpui::{Div, FontWeight, ParentElement, Rgba, SharedString, Styled, div, font};

use crate::{
    snapshot::MemPlan,
    strings::{Locale, t_in},
    theme::{MONO_FONT, PANEL_PADDING, PANEL_RADIUS, Theme, UI_FONT},
    views::{Scale, topbar::fmt},
    widgets::{Lb, SegBar}
};

/// The memory banner: the warning colours and text while free memory is
/// under the low threshold, the quiet pair otherwise.
#[must_use]
pub fn banner(plan: &MemPlan, locale: Locale, theme: &Theme) -> (Rgba, Rgba, String) {
    if plan.low {
        (theme.warn_bg, theme.warn_fg, t_in("mem.warn.low", locale))
    } else {
        let free = plan.total_gib - plan.used_gib;
        (
            theme.ok_bg,
            theme.muted,
            t_in("mem.note.ok", locale).replace("%gib%", &fmt(free, 0))
        )
    }
}

/// The legend row of one memory segment: the swatch and the GiB share.
fn legend_item(label: &str, gib: f64, color: Rgba, sc: Scale, theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(sc.px(5.0))
        .child(div().size(sc.px(9.0)).rounded(sc.px(2.0)).bg(color))
        .child(
            div()
                .font(font(UI_FONT))
                .text_size(sc.txt(12.0))
                .text_color(theme.muted)
                .whitespace_nowrap()
                .child(SharedString::from(format!("{} {}", label, fmt(gib, 1))))
        )
}

/// The memory panel: the used / total line, the segment bar, the legend,
/// and the banner.
pub(super) fn memory_panel(plan: &MemPlan, locale: Locale, sc: Scale, theme: &Theme) -> Div {
    let (bg, fg, note) = banner(plan, locale, theme);
    div()
        .flex()
        .flex_col()
        .gap(sc.px(8.0))
        .bg(theme.panel_bg)
        .border_1()
        .border_color(theme.panel_border)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .justify_between()
                .child(Lb::new(t_in("mem.title", locale), theme.muted))
                .child(
                    div()
                        .font(font(MONO_FONT))
                        .text_size(sc.txt(14.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text)
                        .whitespace_nowrap()
                        .child(SharedString::from(format!(
                            "{} / {} {}",
                            fmt(plan.used_gib, 0),
                            fmt(plan.total_gib, 0),
                            t_in("unit.gib", locale)
                        )))
                )
        )
        .child(SegBar {
            segments: plan.segments.clone()
        })
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_x(sc.px(12.0))
                .gap_y(sc.px(3.0))
                .children(
                    plan.segments
                        .iter()
                        .map(|seg| legend_item(&seg.label, seg.gib, seg.color, sc, theme))
                )
        )
        .child(
            div()
                .font(font(UI_FONT))
                .text_size(sc.txt(12.0))
                .line_height(sc.px(16.0))
                .px(sc.px(8.0))
                .py(sc.px(6.0))
                .rounded(sc.px(8.0))
                .bg(bg)
                .text_color(fg)
                .child(SharedString::from(note))
        )
}

#[cfg(test)]
mod tests {
    use xenon::{
        config::Config,
        server::StatusOutput,
        system::machine::{CpuInfo, KernelInfo, MachineInfo, MemoryInfo}
    };

    use crate::{
        snapshot::{self, MemPlan},
        strings::Locale,
        theme::{MUTED, OK_BG, Theme, WARN_BG, WARN_FG}
    };

    const GIB_BYTES: u64 = 1 << 30;

    fn machine(available_gib: u64) -> MachineInfo {
        MachineInfo {
            cpu:     CpuInfo {
                model:   "test".to_string(),
                threads: 32
            },
            memory:  MemoryInfo {
                total:     128 * GIB_BYTES,
                available: available_gib * GIB_BYTES,
                swap:      0
            },
            gpu:     None,
            npu:     None,
            disk:    None,
            kernel:  KernelInfo {
                release:    "test".to_string(),
                parameters: vec![]
            },
            runtime: None
        }
    }

    fn plan_with_free(available_gib: u64) -> MemPlan {
        let config = Config::default();
        let machine = machine(available_gib);
        snapshot::mem_plan(
            &config,
            &StatusOutput::default(),
            &machine,
            &[],
            &crate::theme::Theme::default()
        )
    }

    #[test]
    fn the_memory_banner_flips_when_free_falls_under_ten_gib() {
        let tight = plan_with_free(5);
        let (bg, fg, note) = super::banner(&tight, Locale::Russian, &Theme::default());
        assert_eq!(bg, WARN_BG);
        assert_eq!(fg, WARN_FG);
        assert!(note.contains("10"));

        let roomy = plan_with_free(30);
        let (bg, fg, note) = super::banner(&roomy, Locale::Russian, &Theme::default());
        assert_eq!(bg, OK_BG);
        assert_eq!(fg, MUTED);
        assert!(note.contains("30"));
    }
}
