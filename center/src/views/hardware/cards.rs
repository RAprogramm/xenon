// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The device cards: the card widget with its big load, sparkline, and
//! stat pairs, plus the GPU stat builder.

use gpui::{
    Div, FontWeight, IntoElement, ParentElement, RenderOnce, Rgba, SharedString, Styled, Window,
    div, font
};

use super::History;
use crate::{
    strings::{self, Locale, t_in},
    theme::{
        MONO_FONT, PANEL_PADDING, PANEL_RADIUS, SPARKLINE_HEIGHT, SPARKLINE_VIEWBOX_HEIGHT,
        SPARKLINE_VIEWBOX_WIDTH, Theme, UI_FONT
    },
    views::Scale,
    widgets::{Sparkline, fmt, sparkline_points}
};

/// The width of the big load span on a device card, in design pixels:
/// wide enough for the three digits of a full percentage, so the load
/// never shifts the % unit or the card neighbours when the value changes
/// digits.
const LOAD_WIDTH: f32 = 52.0;

/// The minimum width of a stat value, in design pixels: wide enough for
/// a three-digit reading plus its unit, so the three stat pairs hold
/// their columns when one of them gains a digit.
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
        .child(crate::widgets::Lb::new(label, theme.muted))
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
#[derive(IntoElement)]
pub(super) struct DeviceCard {
    title:    SharedString,
    color:    Rgba,
    load:     Option<f64>,
    spec:     SharedString,
    spark_id: SharedString,
    values:   Vec<f64>,
    stats:    Vec<(String, String)>,
    compact:  bool,
    sc:       Scale,
    theme:    Theme
}

impl DeviceCard {
    /// A card carrying the device name and its accent, on the theme.
    pub(super) fn new(title: impl Into<SharedString>, color: Rgba, theme: &Theme) -> Self {
        let title = title.into();
        Self {
            spark_id: title.clone(),
            title,
            color,
            load: None,
            spec: SharedString::default(),
            values: Vec::new(),
            stats: Vec::new(),
            compact: false,
            sc: Scale::for_size(crate::theme::WINDOW_WIDTH, crate::theme::WINDOW_HEIGHT),
            theme: *theme
        }
    }

    /// Sets the busy share the big figure shows, `None` reading a dash.
    pub(super) const fn load(mut self, load: Option<f64>) -> Self {
        self.load = load;
        self
    }

    /// Sets the spec line under the title.
    pub(super) fn spec(mut self, spec: impl Into<SharedString>) -> Self {
        self.spec = spec.into();
        self
    }

    /// Feeds the sparkline from one load history, naming the chart after
    /// the card so sibling charts keep their own hover state.
    pub(super) fn history(mut self, id: impl Into<SharedString>, history: &History) -> Self {
        self.spark_id = id.into();
        self.values = history.spark_values();
        self
    }

    /// Sets the three stat pairs under the sparkline.
    pub(super) fn stats(mut self, stats: &[(&str, String)]) -> Self {
        self.stats = stats
            .iter()
            .map(|(label, value)| ((*label).to_string(), value.clone()))
            .collect();
        self
    }

    /// Tightens the padding and the sparkline on a short window.
    pub(super) const fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// Sets the density the card measures with.
    pub(super) const fn scale(mut self, sc: Scale) -> Self {
        self.sc = sc;
        self
    }

    /// The padding the compact mode asks for.
    fn padding(&self) -> gpui::Pixels {
        if self.compact {
            self.sc.px(10.0)
        } else {
            self.sc.px(f32::from(PANEL_PADDING))
        }
    }

    /// The sparkline band the compact mode asks for.
    fn spark_height(&self) -> gpui::Pixels {
        if self.compact {
            self.sc.px(24.0)
        } else {
            self.sc.px(f32::from(SPARKLINE_HEIGHT))
        }
    }

    /// The header row: the swatch and name beside the big load and its
    /// percent unit.
    fn header(&self) -> Div {
        let sc = self.sc;
        let theme = &self.theme;
        let load_text = self
            .load
            .map_or_else(|| "—".to_string(), |v| fmt(v * 100.0, 0));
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
                    .child(div().size(sc.px(10.0)).rounded(sc.px(3.0)).bg(self.color))
                    .child(
                        div()
                            .font(font(MONO_FONT))
                            .text_size(sc.txt(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text)
                            .whitespace_nowrap()
                            .child(self.title.clone())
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
                            .text_color(if self.load.is_some() {
                                self.color
                            } else {
                                theme.muted
                            })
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
    }

    /// The whole card: the header, the spec line, the sparkline, and the
    /// stat pairs on the panel ground.
    fn card(self) -> Div {
        let sc = self.sc;
        let theme = self.theme;
        let spark_height = self.spark_height();
        let points = sparkline_points(
            &self.values,
            f64::from(SPARKLINE_VIEWBOX_WIDTH),
            f64::from(SPARKLINE_VIEWBOX_HEIGHT)
        );
        div()
            .flex()
            .flex_col()
            .gap(sc.px(6.0))
            .bg(theme.panel_bg)
            .border_1()
            .border_color(theme.panel_border)
            .rounded(sc.px(f32::from(PANEL_RADIUS)))
            .p(self.padding())
            .overflow_hidden()
            .child(self.header())
            .child(
                div()
                    .font(font(UI_FONT))
                    .text_size(sc.txt(12.0))
                    .text_color(theme.muted)
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .overflow_hidden()
                    .child(self.spec)
            )
            .child(Sparkline {
                height: spark_height,
                id: self.spark_id,
                points,
                color: self.color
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
                        self.stats
                            .iter()
                            .map(|(label, value)| stat(label, value, sc, &theme))
                    )
            )
    }
}

impl RenderOnce for DeviceCard {
    fn render(self, _window: &mut Window, _cx: &mut gpui::App) -> impl IntoElement {
        self.card().into_any_element()
    }
}

/// The three stat values of the GPU card: the clock has no source on
/// this kernel and reads a dash; power and temperature come from the
/// telemetry the snapshot carries.
pub(super) fn gpu_stat_values(
    telemetry: Option<&fleet_models::telemetry::GpuTelemetry>,
    locale: Locale
) -> [String; 3] {
    [
        "—".to_string(),
        telemetry.and_then(|card| card.power_w).map_or_else(
            || "—".to_string(),
            |w| format!("{} {}", fmt(w, 0), t_in("unit.w", locale))
        ),
        telemetry.and_then(|card| card.temperature_c).map_or_else(
            || "—".to_string(),
            |c| format!("{} {}", fmt(c, 0), t_in("unit.c", locale))
        )
    ]
}
