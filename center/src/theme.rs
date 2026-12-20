// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Every design token the command center draws with, copied from the
//! mockup. No view hardcodes a color, radius, or size — they come from here.

use gpui::{Pixels, Rgba, SharedString, px};

/// The UI family the mockup sets on the page.
pub const UI_FONT: SharedString = SharedString::new_static("Onest");

/// The mono family the mockup sets on `.mono` and `.lb` text.
pub const MONO_FONT: SharedString = SharedString::new_static("JetBrains Mono");

/// The colour an rgb triple names, as gpui stores it.
const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0
    }
}

pub const PAGE_BG: Rgba = rgb(0x0E, 0x0F, 0x0C);
pub const PANEL_BG: Rgba = rgb(0x16, 0x18, 0x14);
pub const PANEL_BORDER: Rgba = rgb(0x2C, 0x2F, 0x28);
pub const TEXT: Rgba = rgb(0xEC, 0xE9, 0xDD);
pub const MUTED: Rgba = rgb(0x9A, 0x97, 0x8B);
pub const JOURNAL_TEXT: Rgba = rgb(0xC9, 0xC6, 0xB8);
pub const BORDER_SOFT: Rgba = rgb(0x3A, 0x3D, 0x34);
pub const BORDER_BTN: Rgba = rgb(0x4A, 0x4D, 0x43);
pub const DIM: Rgba = rgb(0x6A, 0x6D, 0x62);
pub const GPU: Rgba = rgb(0xFF, 0x7A, 0x1A);
pub const NPU: Rgba = rgb(0x3D, 0xD6, 0xC6);
pub const CPU: Rgba = rgb(0xB7, 0xB2, 0xA0);
pub const GREEN: Rgba = rgb(0x7B, 0xE0, 0x7B);
pub const AMBER: Rgba = rgb(0xF5, 0xB0, 0x4A);
pub const WARN_BG: Rgba = rgb(0x3A, 0x1A, 0x14);
pub const WARN_FG: Rgba = rgb(0xFF, 0xB1, 0x99);
pub const OK_BG: Rgba = rgb(0x1D, 0x1F, 0x1A);
pub const PILL_ON_BG: Rgba = rgb(0x1E, 0x3A, 0x21);
pub const PILL_OFF_BG: Rgba = rgb(0x2C, 0x2F, 0x28);
pub const PILL_OFF_DOT: Rgba = rgb(0x8A, 0x84, 0x72);
pub const CHIP_ON_BG: Rgba = rgb(0x12, 0x30, 0x2E);
pub const MODEL_ON_BG: Rgba = rgb(0x2A, 0x1A, 0x0E);
pub const TOGGLE_ON_BG: Rgba = rgb(0x2A, 0x2D, 0x24);
pub const KV_ON_BG: Rgba = rgb(0xEC, 0xE9, 0xDD);
pub const KV_ON_FG: Rgba = rgb(0x0E, 0x0F, 0x0C);

pub const SEG_WEIGHTS: Rgba = rgb(0xFF, 0x7A, 0x1A);
pub const SEG_KV: Rgba = rgb(0xE3, 0xC0, 0x4A);
pub const SEG_WORK: Rgba = rgb(0xA5, 0x50, 0x2A);
pub const SEG_NPU: Rgba = rgb(0x3D, 0xD6, 0xC6);
pub const SEG_SYSTEM: Rgba = rgb(0x6A, 0x6D, 0x62);
pub const SEG_FREE: Rgba = rgb(0x2C, 0x2F, 0x28);

pub const WINDOW_WIDTH: Pixels = px(1440.0);
pub const WINDOW_HEIGHT: Pixels = px(900.0);
pub const PAGE_PADDING: Pixels = px(16.0);
pub const COLUMN_GAP: Pixels = px(12.0);
pub const PANEL_PADDING: Pixels = px(14.0);
pub const PANEL_GAP: Pixels = px(10.0);
pub const HEADER_HEIGHT: Pixels = px(64.0);
pub const LEFT_COLUMN: Pixels = px(280.0);
pub const RIGHT_COLUMN: Pixels = px(330.0);
pub const CONTROL_HEIGHT: Pixels = px(44.0);
pub const MODEL_CARD_MIN_HEIGHT: Pixels = px(76.0);
pub const MEMORY_BAR_HEIGHT: Pixels = px(20.0);
pub const PANEL_RADIUS: Pixels = px(14.0);
pub const CONTROL_RADIUS: Pixels = px(10.0);
pub const BAR_RADIUS: Pixels = px(6.0);
pub const PILL_RADIUS: Pixels = px(999.0);

pub const LB_SIZE: Pixels = px(12.0);
pub const LB_TRACKING: f32 = 0.08;
pub const KPI_SIZE: Pixels = px(22.0);
pub const KPI_TRACKING: f32 = -0.03;
pub const LOAD_VALUE_SIZE: Pixels = px(28.0);
pub const MONO_SIZE: Pixels = px(12.0);
pub const TITLE_SIZE: Pixels = px(19.0);
pub const SUBTITLE_SIZE: Pixels = px(12.0);
pub const LOGO_SIZE: Pixels = px(34.0);
pub const SPARKLINE_VIEWBOX_WIDTH: f32 = 280.0;
pub const SPARKLINE_VIEWBOX_HEIGHT: f32 = 48.0;
pub const SPARKLINE_HEIGHT: Pixels = px(40.0);
pub const SPARKLINE_STROKE: Pixels = px(2.0);
pub const SPARKLINE_FILL_OPACITY: f32 = 0.16;

#[cfg(test)]
mod tests {
    use gpui::Rgba;

    use super::*;

    /// The f32 channel value one byte pair of the fixture names.
    fn byte(hex: &str, at: usize) -> f32 {
        f32::from(u8::from_str_radix(&hex[at..at + 2], 16).expect("the fixture is hex"))
    }

    /// The rgb triple a hex string names, in the channels gpui stores.
    fn channels(hex: &str) -> [f32; 3] {
        [byte(hex, 0), byte(hex, 2), byte(hex, 4)]
    }

    /// Whether a token lands on the hex the mockup names, within rounding.
    fn same(color: Rgba, hex: &str) -> bool {
        let [r, g, b] = channels(hex);
        (color.r - r / 255.0).abs() < 0.004
            && (color.g - g / 255.0).abs() < 0.004
            && (color.b - b / 255.0).abs() < 0.004
    }

    #[test]
    fn the_palette_matches_the_mockup() {
        assert!(same(PAGE_BG, "0E0F0C"));
        assert!(same(PANEL_BG, "161814"));
        assert!(same(PANEL_BORDER, "2C2F28"));
        assert!(same(TEXT, "ECE9DD"));
        assert!(same(MUTED, "9A978B"));
        assert!(same(GPU, "FF7A1A"));
        assert!(same(NPU, "3DD6C6"));
        assert!(same(CPU, "B7B2A0"));
        assert!(same(GREEN, "7BE07B"));
        assert!(same(AMBER, "F5B04A"));
    }

    /// The pixel value a token carries.
    fn pixels(token: Pixels) -> f32 {
        f32::from(token)
    }

    #[test]
    fn the_font_families_match_the_mockup() {
        assert_eq!(UI_FONT.as_ref(), "Onest");
        assert_eq!(MONO_FONT.as_ref(), "JetBrains Mono");
    }

    #[test]
    fn the_geometry_matches_the_mockup() {
        assert_eq!(pixels(PANEL_RADIUS), 14.0);
        assert_eq!(pixels(CONTROL_RADIUS), 10.0);
        assert_eq!(pixels(BAR_RADIUS), 6.0);
        assert_eq!(pixels(PILL_RADIUS), 999.0);
        assert_eq!(pixels(PANEL_PADDING), 14.0);
        assert_eq!(pixels(PANEL_GAP), 10.0);
        assert_eq!(pixels(PAGE_PADDING), 16.0);
        assert_eq!(pixels(COLUMN_GAP), 12.0);
        assert_eq!(pixels(HEADER_HEIGHT), 64.0);
        assert_eq!(pixels(LEFT_COLUMN), 280.0);
        assert_eq!(pixels(RIGHT_COLUMN), 330.0);
        assert_eq!(pixels(CONTROL_HEIGHT), 44.0);
        assert_eq!(pixels(MODEL_CARD_MIN_HEIGHT), 76.0);
        assert_eq!(pixels(MEMORY_BAR_HEIGHT), 20.0);
    }
}
