// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The hardware column: the three device cards with their load
//! sparklines and stat pairs, and the memory panel below them.

use gpui::{Div, FontWeight, IntoElement, ParentElement, Rgba, SharedString, Styled, div, font};

use super::{Scale, topbar::fmt};
use crate::{
    snapshot::{MemPlan, Snapshot},
    strings::{self, Locale, t_in},
    theme::{
        COLUMN_GAP, GPU, MONO_FONT, MUTED, NPU, OK_BG, PANEL_BG, PANEL_BORDER, PANEL_PADDING,
        PANEL_RADIUS, SPARKLINE_HEIGHT, SPARKLINE_VIEWBOX_HEIGHT, SPARKLINE_VIEWBOX_WIDTH, TEXT,
        UI_FONT, WARN_BG, WARN_FG
    },
    widgets::{Lb, SegBar, Sparkline, sparkline_points}
};

/// The number of samples the load history keeps.
const HISTORY_LEN: usize = 30;

/// The width of the big load span on a device card, as a share of the
/// design width: wide enough for the three digits of a full percentage,
/// so the load never shifts the % unit or the card neighbours when the
/// value changes digits.
const LOAD_WIDTH: f32 = 52.0;

/// The minimum width of a stat value, as a share of the design width:
/// wide enough for a three-digit reading plus its unit, so the three
/// stat pairs hold their columns when one of them gains a digit.
const STAT_VALUE_WIDTH: f32 = 56.0;

/// The load history of one metric: the newest `HISTORY_LEN` samples,
/// the oldest dropped past the window.
#[derive(Debug, Default)]
pub struct History {
    samples: Vec<f64>
}

impl History {
    /// An empty history.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one sample, dropping the oldest past the window.
    pub fn push(&mut self, sample: f64) {
        if self.samples.len() == HISTORY_LEN {
            self.samples.remove(0);
        }
        self.samples.push(sample);
    }

    /// The samples, oldest first.
    #[must_use]
    pub fn values(&self) -> &[f64] {
        &self.samples
    }

    /// The values the sparkline draws: a flat baseline while the metric
    /// carries no samples.
    #[must_use]
    pub fn spark_values(&self) -> Vec<f64> {
        if self.samples.is_empty() {
            vec![0.0; HISTORY_LEN]
        } else {
            self.samples.clone()
        }
    }
}

/// The memory banner: the warning colours and text while free memory is
/// under the low threshold, the quiet pair otherwise.
#[must_use]
pub fn banner(plan: &MemPlan, locale: Locale) -> (Rgba, Rgba, String) {
    if plan.low {
        (WARN_BG, WARN_FG, t_in("mem.warn.low", locale))
    } else {
        let free = plan.total_gib - plan.used_gib;
        (
            OK_BG,
            MUTED,
            t_in("mem.note.ok", locale).replace("%gib%", &fmt(free, 0))
        )
    }
}

/// A count as the display value `fmt` takes; counts past `u32::MAX`
/// saturate, which no real core count or model count reaches.
fn count(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

/// One stat pair of a device card: the caps label and the mono value.
fn stat(label: &str, value: &str, sc: Scale) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(sc.px(1.0))
        .child(Lb::new(label))
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(if value == "—" { MUTED } else { TEXT })
                .whitespace_nowrap()
                .min_w(sc.px(STAT_VALUE_WIDTH))
                .child(SharedString::from(value))
        )
}

/// One device card: the swatch and name beside the big load, the spec
/// line, the load sparkline, and the three stat pairs. A card without
/// a load source draws the flat baseline and dashes.
#[allow(clippy::too_many_arguments)]
fn device_card(
    title: &str,
    color: Rgba,
    load: Option<f64>,
    spec: &str,
    history: &History,
    stats: &[(&str, String)],
    compact: bool,
    sc: Scale
) -> Div {
    let load_text = load.map_or_else(|| "—".to_string(), |v| fmt(v * 100.0, 0));
    let values = history.spark_values();
    let points = sparkline_points(
        &values,
        f64::from(SPARKLINE_VIEWBOX_WIDTH),
        f64::from(SPARKLINE_VIEWBOX_HEIGHT)
    );
    let spark_height = if compact {
        sc.px(24.0)
    } else {
        sc.px(f32::from(SPARKLINE_HEIGHT))
    };
    let padding = if compact {
        sc.px(10.0)
    } else {
        sc.px(f32::from(PANEL_PADDING))
    };
    div()
        .flex()
        .flex_col()
        .gap(sc.px(6.0))
        .bg(PANEL_BG)
        .border_1()
        .border_color(PANEL_BORDER)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(padding)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .items_end()
                .justify_between()
                .gap(sc.px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(sc.px(8.0))
                        .child(div().size(sc.px(10.0)).rounded(sc.px(3.0)).bg(color))
                        .child(
                            div()
                                .font(font(MONO_FONT))
                                .text_size(sc.txt(18.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(TEXT)
                                .whitespace_nowrap()
                                .child(SharedString::from(title))
                        )
                )
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(sc.px(2.0))
                        .child(
                            div()
                                .font(font(MONO_FONT))
                                .text_size(sc.txt(28.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if load.is_some() { color } else { MUTED })
                                .whitespace_nowrap()
                                .min_w(sc.px(LOAD_WIDTH))
                                .child(SharedString::from(load_text))
                        )
                        .child(
                            div()
                                .font(font(MONO_FONT))
                                .text_size(sc.txt(13.0))
                                .text_color(MUTED)
                                .child(SharedString::from(t_in("unit.pct", strings::locale())))
                        )
                )
        )
        .child(
            div()
                .font(font(UI_FONT))
                .text_size(sc.txt(12.0))
                .text_color(MUTED)
                .whitespace_nowrap()
                .text_ellipsis()
                .overflow_hidden()
                .child(SharedString::from(spec))
        )
        .child(Sparkline {
            points,
            color,
            height: spark_height
        })
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .justify_between()
                .gap_x(sc.px(6.0))
                .gap_y(sc.px(4.0))
                .children(stats.iter().map(|(label, value)| stat(label, value, sc)))
        )
}

/// The legend row of one memory segment: the swatch and the GiB share.
fn legend_item(label: &str, gib: f64, color: Rgba, sc: Scale) -> Div {
    div()
        .flex()
        .items_center()
        .gap(sc.px(5.0))
        .child(div().size(sc.px(9.0)).rounded(sc.px(2.0)).bg(color))
        .child(
            div()
                .font(font(UI_FONT))
                .text_size(sc.txt(12.0))
                .text_color(MUTED)
                .whitespace_nowrap()
                .child(SharedString::from(format!("{} {}", label, fmt(gib, 1))))
        )
}

/// The memory panel: the used / total line, the segment bar, the legend,
/// and the banner.
fn memory_panel(plan: &MemPlan, locale: Locale, sc: Scale) -> Div {
    let (bg, fg, note) = banner(plan, locale);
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
        .child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .justify_between()
                .child(Lb::new(t_in("mem.title", locale)))
                .child(
                    div()
                        .font(font(MONO_FONT))
                        .text_size(sc.txt(14.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(TEXT)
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
                        .map(|seg| legend_item(&seg.label, seg.gib, seg.color, sc))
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

/// The three stat values of the GPU card: the clock has no source on
/// this kernel and reads a dash; power and temperature come from the
/// telemetry read of the first device.
fn gpu_stat_values(
    telemetry: Option<&fleet_models::telemetry::Telemetry>,
    locale: Locale
) -> [String; 3] {
    [
        "—".to_string(),
        telemetry
            .as_ref()
            .and_then(|t| t.gpu.as_ref())
            .and_then(|g| g.power_w)
            .map_or_else(
                || "—".to_string(),
                |w| format!("{} {}", fmt(w, 0), t_in("unit.w", locale))
            ),
        telemetry
            .as_ref()
            .and_then(|t| t.gpu.as_ref())
            .and_then(|g| g.temperature_c)
            .map_or_else(
                || "—".to_string(),
                |c| format!("{} {}", fmt(c, 0), t_in("unit.c", locale))
            )
    ]
}

/// The hardware column: the three device cards and the memory panel.
///
/// The GPU card reads its load from the shared telemetry history; the
/// NPU and CPU cards carry no load source on this kernel and draw the
/// flat baseline with dashes until one exists. The column takes its
/// width from the body row's weights and every metric from the density
/// the window asks for.
#[must_use]
pub fn hardware_column(
    s: &Snapshot,
    gpu_load: &History,
    locale: Locale,
    compact: bool,
    sc: Scale
) -> impl IntoElement {
    let gpu = s.machine.gpu.as_ref();
    let npu = s.machine.npu.as_ref();
    let telemetry = fleet_models::telemetry::first_device()
        .map(|device| fleet_models::telemetry::read(&device));
    let busy = telemetry
        .as_ref()
        .and_then(|t| t.gpu.as_ref().and_then(|g| g.busy));
    let gpu_busy = busy.or_else(|| gpu_load.values().last().copied());
    let gpu_spec = gpu.map_or_else(|| "—".to_string(), |info| info.name.clone());
    let npu_spec = npu.map_or_else(
        || "—".to_string(),
        |info| format!("{} · {}", info.driver, t_in("spec.npu.note", locale))
    );
    let cores = s.machine.cpu.threads / 2;
    let cpu_spec = t_in("spec.cpu", locale)
        .replace("%model%", &s.machine.cpu.model)
        .replace("%cores%", &fmt(count(cores), 0))
        .replace("%threads%", &fmt(count(s.machine.cpu.threads), 0));
    let npu_models = s
        .fleet
        .iter()
        .filter(|model| {
            model.device == xenon::model_catalog::Device::Npu
                && model.state == xenon::fleet::FleetState::Installed
        })
        .count();
    let clock_label = t_in("stat.clock", locale);
    let power_label = t_in("stat.power", locale);
    let temp_label = t_in("stat.temp", locale);
    let models_label = t_in("stat.models", locale);
    let gpu_values = gpu_stat_values(telemetry.as_ref(), locale);
    let gpu_stats = [
        (clock_label.as_str(), gpu_values[0].clone()),
        (power_label.as_str(), gpu_values[1].clone()),
        (temp_label.as_str(), gpu_values[2].clone())
    ];
    let dash = "—".to_string();
    let npu_stats = [
        (models_label.as_str(), fmt(count(npu_models), 0)),
        (power_label.as_str(), dash.clone()),
        (temp_label.as_str(), dash.clone())
    ];
    let cpu_stats = [
        (clock_label.as_str(), dash.clone()),
        (power_label.as_str(), dash.clone()),
        (temp_label.as_str(), dash)
    ];
    let gap = if compact {
        sc.px(8.0)
    } else {
        sc.px(f32::from(COLUMN_GAP))
    };
    div()
        .flex()
        .flex_col()
        .gap(gap)
        .child(device_card(
            &t_in("card.gpu", locale),
            GPU,
            gpu_busy,
            &gpu_spec,
            gpu_load,
            &gpu_stats,
            compact,
            sc
        ))
        .child(device_card(
            &t_in("card.npu", locale),
            NPU,
            None,
            &npu_spec,
            &History::new(),
            &npu_stats,
            compact,
            sc
        ))
        .child(device_card(
            &t_in("card.cpu", locale),
            TEXT,
            None,
            &cpu_spec,
            &History::new(),
            &cpu_stats,
            compact,
            sc
        ))
        .child(memory_panel(&s.mem, locale, sc).flex_grow(1.0))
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
        theme::{MUTED, OK_BG, WARN_BG, WARN_FG}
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
        snapshot::mem_plan(&config, &StatusOutput::default(), &machine, &[])
    }

    #[test]
    fn the_history_drops_the_oldest_past_thirty_samples() {
        let mut history = super::History::new();
        for i in 1..=31u32 {
            history.push(f64::from(i));
        }
        assert_eq!(history.values().len(), 30);
        assert_eq!(history.values().first(), Some(&2.0));
        assert_eq!(history.values().last(), Some(&31.0));
    }

    #[test]
    fn the_memory_banner_flips_when_free_falls_under_ten_gib() {
        let tight = plan_with_free(5);
        let (bg, fg, note) = super::banner(&tight, Locale::Russian);
        assert_eq!(bg, WARN_BG);
        assert_eq!(fg, WARN_FG);
        assert!(note.contains("10"));

        let roomy = plan_with_free(30);
        let (bg, fg, note) = super::banner(&roomy, Locale::Russian);
        assert_eq!(bg, OK_BG);
        assert_eq!(fg, MUTED);
        assert!(note.contains("30"));
    }
}
