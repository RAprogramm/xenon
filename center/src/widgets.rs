// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The shared widgets every panel composes from: the panel frame, the
//! labels, the buttons and chips, the memory bar, and the load sparkline.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, FontWeight, IntoElement, ParentElement, Pixels, RenderOnce, Rgba,
    SharedString, Styled, Window, div, font, px
};
use gpui_component::{
    Disableable as _,
    button::{Button, Toggle, ToggleVariants as _}
};

use crate::{
    snapshot::Seg,
    theme::{
        BAR_RADIUS, CONTROL_HEIGHT, CONTROL_RADIUS, LB_SIZE, MEMORY_BAR_HEIGHT, MONO_FONT,
        PANEL_PADDING, PANEL_RADIUS, PILL_RADIUS, SPARKLINE_FILL_OPACITY, SPARKLINE_STROKE,
        SPARKLINE_VIEWBOX_HEIGHT, Theme, UI_FONT
    }
};

/// The click callback a pressed button runs.
pub type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The click callback a chip runs, carrying the new checked state.
pub type ChipHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// Rounds a value to a number of decimal places the way the mockup's
/// script does, then swaps the decimal point for a comma.
#[must_use]
pub(crate) fn fmt(value: f64, decimals: usize) -> String {
    let factor = 10f64.powi(i32::try_from(decimals).unwrap_or(i32::MAX));
    format!("{:.*}", decimals, (value * factor).round() / factor).replace('.', ",")
}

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

/// The panel frame: the theme's panel ground and border, rounded,
/// column layout.
#[derive(IntoElement)]
pub struct Panel {
    gap:   Pixels,
    theme: Theme,
    body:  gpui::Div
}

impl Panel {
    /// A panel whose children sit `gap` apart, drawn on the theme's
    /// panel ground with its panel border.
    #[must_use]
    pub fn new(gap: Pixels, theme: Theme) -> Self {
        Self {
            gap,
            theme,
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
            .bg(self.theme.panel_bg)
            .border_1()
            .border_color(self.theme.panel_border)
            .rounded(PANEL_RADIUS)
            .p(PANEL_PADDING)
            .overflow_hidden()
    }
}

/// A small caps label in the mono family, in the caller's colour.
#[derive(IntoElement)]
pub struct Lb {
    text:  SharedString,
    color: Rgba
}

impl Lb {
    /// A label carrying the given text, drawn in the given colour.
    #[must_use]
    pub fn new(text: impl Into<SharedString>, color: Rgba) -> Self {
        Self {
            text: text.into(),
            color
        }
    }
}

impl RenderOnce for Lb {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .font(font(MONO_FONT))
            .text_size(LB_SIZE)
            .text_color(self.color)
            .whitespace_nowrap()
            .child(self.text)
    }
}

/// A 44px control button the component kit draws: pressed states take
/// the accent border and the caller's on-state colours, the resting
/// state the theme's button border and text.
#[derive(IntoElement)]
pub struct PressedButton {
    id:       SharedString,
    label:    SharedString,
    active:   bool,
    accent:   Rgba,
    on_bg:    Rgba,
    on_fg:    Rgba,
    theme:    Theme,
    family:   SharedString,
    size:     Pixels,
    weight:   FontWeight,
    pad_x:    Pixels,
    disabled: bool,
    on_click: Option<ClickHandler>
}

impl PressedButton {
    /// A resting button with the label, in the UI family at 12px
    /// semibold, with the theme's colours behind its states.
    #[must_use]
    pub fn new(label: impl Into<SharedString>, theme: Theme) -> Self {
        let label = label.into();
        Self {
            id: label.clone(),
            label,
            active: false,
            accent: theme.text,
            on_bg: theme.toggle_on_bg,
            on_fg: theme.text,
            theme,
            family: UI_FONT,
            size: px(12.0),
            weight: FontWeight::SEMIBOLD,
            pad_x: px(10.0),
            disabled: false,
            on_click: None
        }
    }

    /// Sets the identity the kit keys the button's focus and state under.
    /// Two buttons that share a label need distinct identities, or they
    /// share one focus state.
    #[must_use]
    pub fn id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = id.into();
        self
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

    /// Marks the button busy: dimmed, and a click does nothing.
    #[must_use]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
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
            (self.theme.border_btn, self.theme.text)
        };
        let mut button = Button::new(self.id)
            .rounded(CONTROL_RADIUS)
            .accessibility_label(self.label.clone())
            .disabled(self.disabled)
            .child(
                div()
                    .font(font(self.family))
                    .text_size(self.size)
                    .font_weight(self.weight)
                    .child(self.label)
            );
        if let Some(handler) = self.on_click {
            button = button.on_click(move |event, window, cx| handler(event, window, cx));
        }
        button = button.border_color(border).text_color(fg);
        if self.active {
            button = button.bg(self.on_bg);
        }
        if self.disabled {
            button = button.opacity(0.45);
        }
        button.h(CONTROL_HEIGHT).px(self.pad_x)
    }
}

/// A specialist chip the component kit draws as a toggle: 44px, a
/// state dot, and the mono model name. The state colours come from the
/// theme the caller carries.
#[derive(IntoElement)]
pub struct Chip {
    /// The identity the kit keys the chip's focus and state under.
    pub id:        SharedString,
    /// The model name the chip shows.
    pub name:      SharedString,
    /// The dot's ring colour.
    pub dot_color: Rgba,
    /// The dot's fill colour.
    pub dot_fill:  Rgba,
    /// Whether the specialist is loaded.
    pub active:    bool,
    /// The model name's font size, scaled by the caller.
    pub size:      Pixels,
    /// Runs when the chip is clicked.
    pub on_click:  ChipHandler,
    /// The theme the chip's state colours come from.
    pub theme:     Theme,
    /// Whether the chip is busy: dimmed, and a click does nothing.
    pub disabled:  bool
}

impl RenderOnce for Chip {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let on_click = self.on_click;
        let (bg, border, fg) = if self.active {
            (self.theme.chip_on_bg, self.theme.npu, self.theme.text)
        } else {
            (
                gpui::rgba(0x0000_0000),
                self.theme.border_soft,
                self.theme.muted
            )
        };
        let mut chip = Toggle::new(self.id)
            .outline()
            .checked(self.active)
            .disabled(self.disabled)
            .child(
                div()
                    .size(px(9.0))
                    .rounded(PILL_RADIUS)
                    .border_2()
                    .border_color(self.dot_color)
                    .bg(self.dot_fill)
                    .flex_none()
            )
            .child(
                div()
                    .font(font(MONO_FONT))
                    .text_size(self.size)
                    .font_weight(FontWeight::BOLD)
                    .flex_grow(1.0)
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(self.name)
            );
        chip = chip.on_click(move |next, window, cx| on_click(next, window, cx));
        chip = chip
            .h(CONTROL_HEIGHT)
            .w_full()
            .px(px(8.0))
            .gap(px(7.0))
            .rounded(CONTROL_RADIUS)
            .border_color(border)
            .bg(bg)
            .text_color(fg);
        if self.disabled {
            chip = chip.opacity(0.45);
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

/// The load sparkline: one column per sample, the capped area fill of
/// the mockup's polygon.
///
/// Each column carries the line as a two pixel cap over the translucent
/// area; an empty history collapses every column to the cap, the flat
/// baseline.
#[derive(IntoElement)]
pub struct Sparkline {
    /// The points in viewBox coordinates, oldest first.
    pub points: Vec<(f64, f64)>,
    /// The stroke and area colour.
    pub color:  Rgba,
    /// The band the columns fill.
    pub height: Pixels
}

impl RenderOnce for Sparkline {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let color = self.color;
        let band = f32::from(self.height);
        div()
            .flex()
            .flex_row()
            .items_end()
            .h(self.height)
            .w_full()
            .overflow_hidden()
            .children(self.points.iter().map(|(_, y)| {
                let share = ((SPARKLINE_VIEWBOX_HEIGHT - narrow(*y)) / SPARKLINE_VIEWBOX_HEIGHT)
                    .clamp(0.0, 1.0);
                let height = (band * share).max(f32::from(SPARKLINE_STROKE));
                div()
                    .flex()
                    .flex_col()
                    .flex_grow(1.0)
                    .h(px(height))
                    .overflow_hidden()
                    .child(div().h(SPARKLINE_STROKE).bg(color))
                    .child(
                        div()
                            .flex_grow(1.0)
                            .bg(color.opacity(SPARKLINE_FILL_OPACITY))
                    )
            }))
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

    #[test]
    fn the_comma_separator_replaces_the_dot() {
        assert_eq!(super::fmt(0.75, 1), "0,8");
        assert_eq!(super::fmt(127.5, 0), "128");
        assert_eq!(super::fmt(70.0, 0), "70");
    }
}
