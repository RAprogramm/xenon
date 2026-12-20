// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The shared widgets every panel composes from: the panel frame, the
//! labels, the buttons and chips, the memory bar, and the load sparkline.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, FontWeight, InteractiveElement, IntoElement, ParentElement, PathBuilder,
    Pixels, RenderOnce, Rgba, SharedString, Styled, Window, canvas, div, font, point, px
};

use crate::{
    snapshot::Seg,
    theme::{
        BAR_RADIUS, BORDER_BTN, BORDER_SOFT, CHIP_ON_BG, CONTROL_HEIGHT, CONTROL_RADIUS, LB_SIZE,
        MEMORY_BAR_HEIGHT, MONO_FONT, MONO_SIZE, MUTED, NPU, PANEL_BG, PANEL_BORDER,
        PANEL_PADDING, PANEL_RADIUS, PILL_RADIUS, SPARKLINE_FILL_OPACITY, SPARKLINE_HEIGHT,
        SPARKLINE_STROKE, SPARKLINE_VIEWBOX_HEIGHT, SPARKLINE_VIEWBOX_WIDTH, TEXT, TOGGLE_ON_BG,
        UI_FONT
    }
};

/// The click callback a chip or pressed button runs.
pub type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Maps normalised load values to viewBox coordinates: `n` values become
/// `n` points spread evenly across the width, with `y = h − v·h`.
#[must_use]
pub fn sparkline_points(values: &[f64], w: f64, h: f64) -> Vec<(f64, f64)> {
    let n = values.len();
    let count = f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let index = f64::from(u32::try_from(i).unwrap_or(u32::MAX));
            let x = if n > 1 {
                index * w / (count - 1.0)
            } else {
                0.0
            };
            (x, h - v * h)
        })
        .collect()
}

/// Narrows a load or coordinate value into the f32 domain the painter
/// speaks, parking NaN and out-of-range values at zero. The single
/// f64→f32 narrowing the widgets need; core has no float `TryFrom`.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn narrow(value: f64) -> f32 {
    if value.is_finite() && value.abs() <= f64::from(f32::MAX) {
        value as f32
    } else {
        0.0
    }
}

/// The panel frame: dark card, soft border, rounded, column layout.
#[derive(IntoElement)]
pub struct Panel {
    gap:  Pixels,
    body: gpui::Div
}

impl Panel {
    /// A panel whose children sit `gap` apart.
    #[must_use]
    pub fn new(gap: Pixels) -> Self {
        Self {
            gap,
            body: div()
        }
    }

    /// Appends one child to the panel.
    #[must_use]
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.body = self.body.child(child);
        self
    }

    /// Appends many children to the panel.
    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        for child in children {
            self.body = self.body.child(child);
        }
        self
    }
}

impl RenderOnce for Panel {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        self.body
            .flex()
            .flex_col()
            .gap(self.gap)
            .bg(PANEL_BG)
            .border_1()
            .border_color(PANEL_BORDER)
            .rounded(PANEL_RADIUS)
            .p(PANEL_PADDING)
            .overflow_hidden()
    }
}

/// A small caps label in the mono family, muted.
#[derive(IntoElement)]
pub struct Lb(SharedString);

impl Lb {
    /// A label carrying the given text.
    #[must_use]
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self(text.into())
    }
}

impl RenderOnce for Lb {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .font(font(MONO_FONT))
            .text_size(LB_SIZE)
            .text_color(MUTED)
            .whitespace_nowrap()
            .child(self.0)
    }
}

/// A 44px control button: pressed states take the accent border and the
/// caller's on-state colours, the resting state the plain button border.
#[derive(IntoElement)]
pub struct PressedButton {
    label:    SharedString,
    active:   bool,
    accent:   Rgba,
    on_bg:    Rgba,
    on_fg:    Rgba,
    family:   SharedString,
    size:     Pixels,
    weight:   FontWeight,
    pad_x:    Pixels,
    on_click: Option<ClickHandler>
}

impl PressedButton {
    /// A resting button with the label, in the UI family at 12px semibold.
    #[must_use]
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label:    label.into(),
            active:   false,
            accent:   TEXT,
            on_bg:    TOGGLE_ON_BG,
            on_fg:    TEXT,
            family:   UI_FONT,
            size:     px(12.0),
            weight:   FontWeight::SEMIBOLD,
            pad_x:    px(10.0),
            on_click: None
        }
    }

    /// Marks the button pressed.
    #[must_use]
    pub const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Sets the border colour while pressed.
    #[must_use]
    pub const fn accent(mut self, accent: Rgba) -> Self {
        self.accent = accent;
        self
    }

    /// Sets the background while pressed.
    #[must_use]
    pub const fn on_bg(mut self, on_bg: Rgba) -> Self {
        self.on_bg = on_bg;
        self
    }

    /// Sets the text colour while pressed.
    #[must_use]
    pub const fn on_fg(mut self, on_fg: Rgba) -> Self {
        self.on_fg = on_fg;
        self
    }

    /// Sets the label's font family.
    #[must_use]
    pub fn family(mut self, family: impl Into<SharedString>) -> Self {
        self.family = family.into();
        self
    }

    /// Sets the label's font size.
    #[must_use]
    pub const fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// Sets the label's font weight.
    #[must_use]
    pub const fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    /// Sets the horizontal padding around the label.
    #[must_use]
    pub const fn pad_x(mut self, pad_x: Pixels) -> Self {
        self.pad_x = pad_x;
        self
    }

    /// Runs the callback when the button is clicked.
    #[must_use]
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for PressedButton {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (border, fg) = if self.active {
            (self.accent, self.on_fg)
        } else {
            (BORDER_BTN, TEXT)
        };
        let on_click = self.on_click;
        let mut button = div()
            .flex()
            .h(CONTROL_HEIGHT)
            .px(self.pad_x)
            .rounded(CONTROL_RADIUS)
            .border_1()
            .border_color(border)
            .text_color(fg)
            .font(font(self.family))
            .text_size(self.size)
            .font_weight(self.weight)
            .items_center()
            .child(self.label);
        button.interactivity().on_click(move |event, window, cx| {
            if let Some(handler) = &on_click {
                handler(event, window, cx);
            }
        });
        if self.active {
            button = button.bg(self.on_bg);
        }
        button
    }
}

/// A specialist chip: 44px, a state dot, and the mono model name.
#[derive(IntoElement)]
pub struct Chip {
    /// The model name the chip shows.
    pub name:      SharedString,
    /// The dot's ring colour.
    pub dot_color: Rgba,
    /// The dot's fill colour.
    pub dot_fill:  Rgba,
    /// Whether the specialist is loaded.
    pub active:    bool,
    /// Runs when the chip is clicked.
    pub on_click:  ClickHandler
}

impl RenderOnce for Chip {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let on_click = self.on_click;
        let (bg, border, fg) = if self.active {
            (Some(CHIP_ON_BG), NPU, TEXT)
        } else {
            (None, BORDER_SOFT, MUTED)
        };
        let mut chip = div()
            .flex()
            .h(CONTROL_HEIGHT)
            .px(px(8.0))
            .rounded(CONTROL_RADIUS)
            .border_1()
            .border_color(border)
            .text_color(fg)
            .font(font(MONO_FONT))
            .text_size(MONO_SIZE)
            .font_weight(FontWeight::BOLD)
            .gap(px(7.0))
            .items_center()
            .child(
                div()
                    .size(px(9.0))
                    .rounded(PILL_RADIUS)
                    .border_2()
                    .border_color(self.dot_color)
                    .bg(self.dot_fill)
            )
            .child(self.name);
        chip.interactivity()
            .on_click(move |event, window, cx| on_click(event, window, cx));
        if let Some(bg) = bg {
            chip = chip.bg(bg);
        }
        chip
    }
}

/// The memory bar: one rounded row of segments, each as wide as its share
/// of the total gibibytes.
#[derive(IntoElement)]
pub struct SegBar {
    /// The segments, drawn left to right in order.
    pub segments: Vec<Seg>
}

impl RenderOnce for SegBar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let total: f64 = self.segments.iter().map(|seg| seg.gib).sum();
        div()
            .h(MEMORY_BAR_HEIGHT)
            .w_full()
            .rounded(BAR_RADIUS)
            .overflow_hidden()
            .flex()
            .children(self.segments.iter().map(|seg| {
                let grow = narrow(seg.gib / total);
                div().bg(seg.color).flex_grow(grow)
            }))
    }
}

/// The load sparkline: a filled area under a 2px polyline, drawn on a
/// 280×48 viewBox stretched to the element.
#[derive(IntoElement)]
pub struct Sparkline {
    /// The points in viewBox coordinates, oldest first.
    pub points: Vec<(f64, f64)>,
    /// The stroke and area colour.
    pub color:  Rgba
}

impl RenderOnce for Sparkline {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let points = self.points;
        let color = self.color;
        canvas(
            move |bounds, _window, _cx| {
                if points.is_empty() {
                    return None;
                }
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                let sx = w / SPARKLINE_VIEWBOX_WIDTH;
                let sy = h / SPARKLINE_VIEWBOX_HEIGHT;
                let scaled: Vec<(f32, f32)> = points
                    .iter()
                    .map(|(x, y)| (narrow(*x) * sx, narrow(*y) * sy))
                    .collect();
                let mut area = PathBuilder::fill();
                area.move_to(point(px(0.0), px(h)));
                for (x, y) in &scaled {
                    area.line_to(point(px(*x), px(*y)));
                }
                area.line_to(point(px(w), px(h)));
                let area = area.build().ok()?;
                let mut line = PathBuilder::stroke(SPARKLINE_STROKE);
                for (i, (x, y)) in scaled.iter().enumerate() {
                    let at = point(px(*x), px(*y));
                    if i == 0 {
                        line.move_to(at);
                    } else {
                        line.line_to(at);
                    }
                }
                let line = line.build().ok()?;
                Some((area, line))
            },
            move |_bounds, paths, window, _cx| {
                if let Some((area, line)) = paths {
                    window.paint_path(area, color.opacity(SPARKLINE_FILL_OPACITY));
                    window.paint_path(line, color);
                }
            }
        )
        .h(SPARKLINE_HEIGHT)
        .w_full()
    }
}

#[cfg(test)]
mod tests {
    use super::sparkline_points;

    #[test]
    fn two_values_map_to_the_two_ends_of_the_viewbox() {
        let points = sparkline_points(&[0.0, 1.0], 280.0, 48.0);
        assert_eq!(points.len(), 2);
        assert_eq!(points[0], (0.0, 48.0));
        assert_eq!(points[1], (280.0, 0.0));
    }

    #[test]
    fn thirty_values_span_the_whole_width_with_equal_steps() {
        let values = vec![0.5; 30];
        let points = sparkline_points(&values, 280.0, 48.0);
        assert_eq!(points.len(), 30);
        assert!((points[0].0 - 0.0).abs() < 1e-9);
        assert!((points[1].0 - 280.0 / 29.0).abs() < 1e-9);
        assert!((points[29].0 - 280.0).abs() < 1e-9);
        assert!((points[15].1 - 24.0).abs() < 1e-9);
    }

    #[test]
    fn a_single_value_lands_on_the_left_edge_at_its_height() {
        let points = sparkline_points(&[0.5], 280.0, 48.0);
        assert_eq!(points, vec![(0.0, 24.0)]);
    }
}
