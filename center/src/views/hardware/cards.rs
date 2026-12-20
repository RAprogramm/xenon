// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The device cards: the card view with its big load, sparkline, and
//! stat pairs, plus the GPU stat builder.

use gpui::{Div, FontWeight, ParentElement, Rgba, SharedString, Styled, div, font};

use super::History;
use crate::{
    strings::{self, Locale, t_in},
    theme::{
        MONO_FONT, PANEL_PADDING, PANEL_RADIUS, SPARKLINE_HEIGHT, SPARKLINE_VIEWBOX_HEIGHT,
        SPARKLINE_VIEWBOX_WIDTH, Theme, UI_FONT
    },
    views::{Scale, topbar::fmt},
    widgets::{Lb, Sparkline, sparkline_points}
};

/// The width of the big load span on a device card, as a share of the
/// design width: wide enough for the three digits of a full percentage,
/// so the load never shifts the % unit or the card neighbours when the
/// value changes digits.
const LOAD_WIDTH: f32 = 52.0;

/// The minimum width of a stat value, as a share of the design width:
/// wide enough for a three-digit reading plus its unit, so the three
/// stat pairs hold their columns when one of them gains a digit.
const STAT_VALUE_WIDTH: f32 = 56.0;

/// A count as the display value `fmt` takes; counts past `u32::MAX`
/// saturate, which no real core count or model count reaches.
pub(super) fn count(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

/// One stat pair of a device card: the caps label and the mono value.
fn stat(label: &str, value: &str, sc: Scale, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(sc.px(1.0))
        .child(Lb::new(label, theme.muted))
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(if value == "—" {
                    theme.muted
                } else {
                    theme.text
                })
                .whitespace_nowrap()
                .min_w(sc.px(STAT_VALUE_WIDTH))
                .child(SharedString::from(value))
        )
}

/// One device card: the swatch and name beside the big load, the spec
/// line, the load sparkline, and the three stat pairs. A card without
/// a load source draws the flat baseline and dashes.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn device_card(
    title: &str,
    color: Rgba,
    load: Option<f64>,
    spec: &str,
    history: &History,
    stats: &[(&str, String)],
    compact: bool,
    sc: Scale,
    theme: &Theme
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
        .bg(theme.panel_bg)
        .border_1()
        .border_color(theme.panel_border)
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
                                .text_color(theme.text)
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
                                .text_color(if load.is_some() { color } else { theme.muted })
                                .whitespace_nowrap()
                                .min_w(sc.px(LOAD_WIDTH))
                                .child(SharedString::from(load_text))
                        )
                        .child(
                            div()
                                .font(font(MONO_FONT))
                                .text_size(sc.txt(13.0))
                                .text_color(theme.muted)
                                .child(SharedString::from(t_in("unit.pct", strings::locale())))
                        )
                )
        )
        .child(
            div()
                .font(font(UI_FONT))
                .text_size(sc.txt(12.0))
                .text_color(theme.muted)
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
                .children(
                    stats
                        .iter()
                        .map(|(label, value)| stat(label, value, sc, theme))
                )
        )
}

/// The three stat values of the GPU card: the clock has no source on
/// this kernel and reads a dash; power and temperature come from the
/// telemetry read of the first device.
pub(super) fn gpu_stat_values(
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
