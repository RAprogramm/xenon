// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The page regions the command center composes: top bar, hardware column,
//! model panel, specialists, and the right column.

use gpui::{Pixels, px};

pub mod confirm;
pub mod hardware;
pub mod models;
pub mod side;
pub mod specialists;
pub mod topbar;

/// The window width under which the top bar drops its secondary facts.
pub const COMPACT_WIDTH: Pixels = px(1280.0);

/// The window height under which the panels tighten their vertical
/// rhythm: smaller gaps, tighter card padding, shorter sparklines.
pub const COMPACT_HEIGHT: Pixels = px(900.0);

/// The two compact modes the layout reads from the window size: the
/// width mode drops secondary facts, the height mode tightens spacing.
#[must_use]
pub fn compact_modes(width: Pixels, height: Pixels) -> (bool, bool) {
    (width < COMPACT_WIDTH, height < COMPACT_HEIGHT)
}

/// The design size the layout is drawn at: the window size at which
/// every metric takes its written value and the scale reads 1.0.
pub const DESIGN_WIDTH: f32 = 1440.0;
pub const DESIGN_HEIGHT: f32 = 900.0;

/// The lowest density the UI accepts: below it text stops being legible
/// and the window stops growing content.
pub const MIN_SCALE: f32 = 0.5;

/// The highest density the UI accepts: above it the metrics outgrow the
/// page they live on.
pub const MAX_SCALE: f32 = 1.5;

/// The lowest the type scale drops: text keeps a readable floor of ninety
/// percent of its written size even while the layout scales below it.
pub const TEXT_MIN: f32 = 0.9;

/// The highest the type scale rises: text stops growing before the
/// metrics do, the way fluid type caps its maximum.
pub const TEXT_MAX: f32 = 1.25;

/// The density multiplier every metric is scaled by.
///
/// 1.0 at the design size, following the smaller of the two window
/// ratios so the whole page grows and shrinks together like a browser
/// zoom, clamped at both ends so the UI never turns to dust.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale(pub f32);

impl Scale {
    /// The scale for a window of the given size.
    #[must_use]
    pub fn for_size(width: Pixels, height: Pixels) -> Self {
        let by_width = f32::from(width) / DESIGN_WIDTH;
        let by_height = f32::from(height) / DESIGN_HEIGHT;
        Self(by_width.min(by_height).clamp(MIN_SCALE, MAX_SCALE))
    }

    /// A length measured at the density of this scale.
    #[must_use]
    pub fn px(&self, value: f32) -> Pixels {
        px(value * self.0)
    }

    /// A font size measured at the density of this scale, clamped between
    /// the readable floor and the readable cap: the fluid-type pattern the
    /// web writes as `clamp(min, preferred, max)`. The layout keeps
    /// scaling past the floor while the text stops shrinking, so a narrow
    /// window compresses the page instead of eroding the words on it.
    #[must_use]
    pub fn txt(&self, value: f32) -> Pixels {
        px((value * self.0).clamp(value * TEXT_MIN, value * TEXT_MAX))
    }
}

/// The column tiers the body reads from the window width: the full
/// three-column layout, the two-column layout without the right
/// column, and the left-only fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Columns {
    /// Hardware, models plus specialists, and the right column.
    Full,
    /// Hardware and the centre column; the right column drops.
    NoRight,
    /// The hardware column alone; the centre column drops.
    LeftOnly
}

/// The width the full layout needs before the right column joins.
pub const FULL_WIDTH: Pixels = px(1280.0);

/// The width under which even the centre column drops.
pub const LEFT_ONLY_WIDTH: Pixels = px(760.0);

/// The column tier for a window of the given width.
#[must_use]
pub fn columns(width: Pixels) -> Columns {
    if width >= FULL_WIDTH {
        Columns::Full
    } else if width >= LEFT_ONLY_WIDTH {
        Columns::NoRight
    } else {
        Columns::LeftOnly
    }
}

#[cfg(test)]
mod tests {
    use gpui::px;

    use super::{Columns, Scale, columns, compact_modes};

    #[test]
    fn the_compact_modes_follow_the_window_size() {
        assert_eq!(compact_modes(px(1440.0), px(1024.0)), (false, false));
        assert_eq!(compact_modes(px(942.0), px(1024.0)), (true, false));
        assert_eq!(compact_modes(px(1440.0), px(700.0)), (false, true));
        assert_eq!(compact_modes(px(900.0), px(600.0)), (true, true));
    }

    #[test]
    fn the_scale_tracks_the_window_and_clamps_at_both_ends() {
        assert_eq!(Scale::for_size(px(1440.0), px(900.0)), Scale(1.0));
        assert_eq!(Scale::for_size(px(1296.0), px(900.0)), Scale(0.9));
        assert_eq!(Scale::for_size(px(936.0), px(1024.0)), Scale(0.65));
        assert_eq!(Scale::for_size(px(1920.0), px(1080.0)), Scale(1.2));
        assert_eq!(Scale::for_size(px(2880.0), px(1800.0)), Scale(1.5));
        assert_eq!(Scale::for_size(px(600.0), px(500.0)), Scale(0.5));
    }

    #[test]
    fn the_scale_applies_to_every_length_it_measures() {
        let scale = Scale(0.5);
        assert_eq!(scale.px(100.0), px(50.0));
        assert_eq!(scale.px(14.0), px(7.0));
    }

    #[test]
    fn the_type_scale_floors_and_caps_against_the_layout_scale() {
        let floored = f32::from(Scale(0.65).txt(12.0));
        assert!((floored - 10.8).abs() < 0.001);
        assert_eq!(Scale(1.0).txt(12.0), px(12.0));
        assert_eq!(Scale(1.5).txt(12.0), px(15.0));
    }

    #[test]
    fn the_column_tiers_follow_the_window_width() {
        assert_eq!(columns(px(1440.0)), Columns::Full);
        assert_eq!(columns(px(1400.0)), Columns::Full);
        assert_eq!(columns(px(1200.0)), Columns::NoRight);
        assert_eq!(columns(px(760.0)), Columns::NoRight);
        assert_eq!(columns(px(700.0)), Columns::LeftOnly);
    }
}
