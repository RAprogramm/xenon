// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Every design token the command center draws with, copied from the
//! mockup. No view hardcodes a color, radius, or size — they come from here.

use gpui::{Pixels, Rgba, SharedString, px};

use crate::palette::load;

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

/// The smallest window the grid stays whole at: the plan's review floor.
pub const MIN_WINDOW_WIDTH: Pixels = px(1280.0);
pub const MIN_WINDOW_HEIGHT: Pixels = px(800.0);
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

/// The colours the views paint with: the mockup palette by default, the
/// desktop colors palette the shell writes when one is live.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// The page ground behind every panel.
    pub page_bg:      Rgba,
    /// The panel and chrome ground.
    pub panel_bg:     Rgba,
    /// Panel borders.
    pub panel_border: Rgba,
    /// Body text on the grounds.
    pub text:         Rgba,
    /// Secondary text, hints and labels.
    pub muted:        Rgba,
    /// Journal rows.
    pub journal_text: Rgba,
    /// Softer inner borders.
    pub border_soft:  Rgba,
    /// Button borders.
    pub border_btn:   Rgba,
    /// The dimmest reading.
    pub dim:          Rgba,
    /// The accent the shell picks for itself.
    pub gpu:          Rgba,
    /// The NPU accent.
    pub npu:          Rgba,
    /// The CPU accent.
    pub cpu:          Rgba,
    /// Health and success.
    pub green:        Rgba,
    /// Caution and warning.
    pub amber:        Rgba,
    /// The ground behind a warning.
    pub warn_bg:      Rgba,
    /// The reading on a warning ground.
    pub warn_fg:      Rgba,
    /// The ground behind an ok pill.
    pub ok_bg:        Rgba,
    /// The ground of a pressed control.
    pub pill_on_bg:   Rgba,
    /// The ground of an idle control.
    pub pill_off_bg:  Rgba,
    /// The dot of an idle control.
    pub pill_off_dot: Rgba,
    /// The ground of a loaded specialist chip.
    pub chip_on_bg:   Rgba,
    /// The ground of a selected model card.
    pub model_on_bg:  Rgba,
    /// The ground of a lit toggle.
    pub toggle_on_bg: Rgba,
    /// The ground of the lit KV preset.
    pub kv_on_bg:     Rgba,
    /// The reading on the lit KV preset.
    pub kv_on_fg:     Rgba,
    /// The weights segment of the memory bar.
    pub seg_weights:  Rgba,
    /// The KV segment of the memory bar.
    pub seg_kv:       Rgba,
    /// The working segment of the memory bar.
    pub seg_work:     Rgba,
    /// The NPU segment of the memory bar.
    pub seg_npu:      Rgba,
    /// The system segment of the memory bar.
    pub seg_system:   Rgba,
    /// The free segment of the memory bar.
    pub seg_free:     Rgba
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            page_bg:      PAGE_BG,
            panel_bg:     PANEL_BG,
            panel_border: PANEL_BORDER,
            text:         TEXT,
            muted:        MUTED,
            journal_text: JOURNAL_TEXT,
            border_soft:  BORDER_SOFT,
            border_btn:   BORDER_BTN,
            dim:          DIM,
            gpu:          GPU,
            npu:          NPU,
            cpu:          CPU,
            green:        GREEN,
            amber:        AMBER,
            warn_bg:      WARN_BG,
            warn_fg:      WARN_FG,
            ok_bg:        OK_BG,
            pill_on_bg:   PILL_ON_BG,
            pill_off_bg:  PILL_OFF_BG,
            pill_off_dot: PILL_OFF_DOT,
            chip_on_bg:   CHIP_ON_BG,
            model_on_bg:  MODEL_ON_BG,
            toggle_on_bg: TOGGLE_ON_BG,
            kv_on_bg:     KV_ON_BG,
            kv_on_fg:     KV_ON_FG,
            seg_weights:  SEG_WEIGHTS,
            seg_kv:       SEG_KV,
            seg_work:     SEG_WORK,
            seg_npu:      SEG_NPU,
            seg_system:   SEG_SYSTEM,
            seg_free:     SEG_FREE
        }
    }
}

impl Theme {
    /// The theme of the live shell: the desktop colors palette when a
    /// shell wrote one this session, the mockup palette otherwise.
    #[must_use]
    pub fn live() -> Self {
        load().map_or_else(Self::default, |colors| Self::from_desktop(&colors))
    }

    /// The theme the desktop colors roles carry, with the grounds the
    /// format does not name derived from them.
    #[must_use]
    pub fn from_desktop(colors: &crate::palette::DesktopColors) -> Self {
        let page_bg = colors.background;
        let panel_bg = colors.chrome;
        Self {
            page_bg,
            panel_bg,
            panel_border: colors.border,
            text: colors.text,
            muted: colors.text_muted,
            journal_text: colors.text,
            border_soft: colors.border,
            border_btn: colors.border,
            dim: colors.text_muted,
            gpu: colors.accent,
            npu: colors.success,
            cpu: colors.text_muted,
            green: colors.success,
            amber: colors.warning,
            warn_bg: mix(panel_bg, colors.error, 0.22),
            warn_fg: colors.error,
            ok_bg: mix(panel_bg, colors.success, 0.10),
            pill_on_bg: mix(panel_bg, colors.success, 0.22),
            pill_off_bg: mix(panel_bg, colors.text_muted, 0.18),
            pill_off_dot: colors.text_muted,
            chip_on_bg: mix(panel_bg, colors.success, 0.16),
            model_on_bg: mix(panel_bg, colors.accent, 0.18),
            toggle_on_bg: mix(panel_bg, colors.text_muted, 0.20),
            kv_on_bg: colors.text,
            kv_on_fg: page_bg,
            seg_weights: colors.accent,
            seg_kv: colors.warning,
            seg_work: mix(page_bg, colors.accent, 0.62),
            seg_npu: colors.success,
            seg_system: colors.text_muted,
            seg_free: colors.border
        }
    }
}

/// The channel-wise mix of the base towards the tint, the tint taking
/// its share of every channel.
fn mix(base: Rgba, tint: Rgba, tint_share: f32) -> Rgba {
    let toward = |channel: f32, tinted: f32| (tinted - channel).mul_add(tint_share, channel);
    Rgba {
        r: toward(base.r, tint.r),
        g: toward(base.g, tint.g),
        b: toward(base.b, tint.b),
        a: 1.0
    }
}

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
    fn the_desktop_palette_replaces_the_mockup_grounds_and_accents() {
        let colors = crate::palette::DesktopColors {
            background:     gpui::rgb(0x0010_1417),
            chrome:         gpui::rgb(0x001c_2024),
            sidebar:        gpui::rgb(0x0018_1c20),
            text:           gpui::rgb(0x00e0_e3e8),
            text_muted:     gpui::rgb(0x00c1_c7ce),
            border:         gpui::rgb(0x008b_9198),
            accent:         gpui::rgb(0x0095_cdf7),
            accent_text:    gpui::rgb(0x0000_344e),
            selection:      gpui::rgb(0x0000_4c6e),
            selection_text: gpui::rgb(0x00e0_e3e8),
            error:          gpui::rgb(0x00ff_9797),
            warning:        gpui::rgb(0x00ea_cb44),
            success:        gpui::rgb(0x0000_dcb6)
        };
        let theme = Theme::from_desktop(&colors);
        assert_eq!(theme.page_bg, colors.background);
        assert_eq!(theme.panel_bg, colors.chrome);
        assert_eq!(theme.panel_border, colors.border);
        assert_eq!(theme.text, colors.text);
        assert_eq!(theme.muted, colors.text_muted);
        assert_eq!(theme.gpu, colors.accent);
        assert_eq!(theme.green, colors.success);
        assert_eq!(theme.amber, colors.warning);
        assert_eq!(theme.warn_fg, colors.error);
        assert_eq!(theme.seg_kv, colors.warning);
        assert_eq!(theme.seg_npu, colors.success);
        assert_eq!(theme.seg_system, colors.text_muted);
        assert_eq!(theme.seg_free, colors.border);
        assert_eq!(theme.kv_on_bg, colors.text);
        assert_eq!(theme.kv_on_fg, theme.page_bg);
        assert_ne!(theme.warn_bg, theme.panel_bg);
        assert_ne!(theme.warn_bg, colors.error);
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
