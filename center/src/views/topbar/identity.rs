// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The identity side of the top bar: the logo, the title column, the
//! status pill, and the version column.

use gpui::{Div, FontWeight, ParentElement, Rgba, SharedString, Styled, div, font, px, svg};

use crate::{
    assets::{LOGO_SVG_ACCENT, LOGO_SVG_BASE, LOGO_SVG_DARK},
    strings::{Locale, t_in},
    theme::{
        AMBER, GPU, GREEN, LOGO_SIZE, MONO_FONT, MUTED, PAGE_BG, PILL_OFF_BG, PILL_OFF_DOT,
        PILL_ON_BG, PILL_RADIUS, SUBTITLE_SIZE, TEXT, TITLE_SIZE, UI_FONT
    },
    views::Scale,
    widgets::Lb
};

/// The CPU model without the GPU suffix: the subtitle keeps the chip
/// name whole, so the ellipsis never lands inside the suffix.
pub(super) fn cpu_short(model: &str) -> &str {
    model.split(" w/").next().unwrap_or(model)
}

/// The version column's three facts: the `v{version}` value, the freshness
/// note, and the colour the note draws in — amber while an update waits,
/// green when current, muted when the server names no version.
pub(super) fn version_block(
    version: Option<&str>,
    update: Option<&str>,
    locale: Locale
) -> (String, String, Rgba) {
    let missing = t_in("value.missing", locale);
    match (version, update) {
        (None, _) => (missing.clone(), missing, MUTED),
        (Some(v), None) => (format!("v{v}"), t_in("version.current", locale), GREEN),
        (Some(v), Some(h)) => (
            format!("v{v}"),
            format!("{} {h}", t_in("version.update", locale)),
            AMBER
        )
    }
}

/// The status pill: a state dot and the running / stopped text, taking
/// the working text while a command runs so a click always answers.
pub(super) fn status_pill(running: bool, working: bool, locale: Locale, sc: Scale) -> Div {
    let text = if working {
        t_in("status.working", locale)
    } else if running {
        t_in("status.running", locale)
    } else {
        t_in("status.stopped", locale)
    };
    let (bg, dot) = if running {
        (PILL_ON_BG, GREEN)
    } else {
        (PILL_OFF_BG, PILL_OFF_DOT)
    };
    div()
        .flex()
        .items_center()
        .gap(sc.px(8.0))
        .px(sc.px(14.0))
        .py(sc.px(8.0))
        .rounded(sc.px(f32::from(PILL_RADIUS)))
        .bg(bg)
        .child(
            div()
                .size(sc.px(10.0))
                .rounded(sc.px(f32::from(PILL_RADIUS)))
                .bg(dot)
        )
        .child(
            div()
                .font(font(UI_FONT))
                .text_size(sc.txt(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(TEXT)
                .whitespace_nowrap()
                .child(text)
        )
}

/// The version column: the caps label, the mono version, and the colored
/// freshness note.
pub(super) fn version_column(
    value: &str,
    note: &str,
    note_color: Rgba,
    locale: Locale,
    sc: Scale
) -> Div {
    let value = SharedString::from(value);
    let note = SharedString::from(note);
    div()
        .flex()
        .flex_col()
        .gap(sc.px(1.0))
        .child(Lb::new(t_in("version.label", locale)))
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(15.0))
                .font_weight(FontWeight::BOLD)
                .text_color(TEXT)
                .whitespace_nowrap()
                .child(value)
        )
        .child(
            div()
                .font(font(UI_FONT))
                .text_size(sc.txt(12.0))
                .text_color(note_color)
                .whitespace_nowrap()
                .child(note)
        )
}

/// The title column: the app name, and the product line beneath it on
/// the wide layout. The subtitle ellipsizes instead of pushing the bar
/// wider than the window.
pub(super) fn title_column(subtitle: Option<&str>, locale: Locale, sc: Scale) -> Div {
    let mut column = div()
        .flex()
        .flex_col()
        .gap(sc.px(1.0))
        .min_w(px(0.0))
        .child(
            div()
                .font(font(UI_FONT))
                .text_size(sc.txt(f32::from(TITLE_SIZE)))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(TEXT)
                .whitespace_nowrap()
                .child(t_in("app.name", locale))
        );
    if let Some(subtitle) = subtitle {
        column = column.child(
            div()
                .font(font(UI_FONT))
                .text_size(sc.txt(f32::from(SUBTITLE_SIZE)))
                .text_color(MUTED)
                .whitespace_nowrap()
                .text_ellipsis()
                .overflow_hidden()
                .child(SharedString::from(subtitle))
        );
    }
    column
}

/// The mockup's mark in three tinted layers: gpui paints every svg as one
/// monochrome mask, so the cream plate, the orange dot and curve, and the
/// two dark dots stack as three absolutely positioned layers of one box.
pub(super) fn logo(sc: Scale) -> Div {
    let side = sc.px(f32::from(LOGO_SIZE));
    let layer = |data: &'static str, tint: Rgba| {
        svg()
            .data(data.as_bytes())
            .size(side)
            .text_color(tint)
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
    };
    div()
        .relative()
        .size(side)
        .flex_none()
        .child(layer(LOGO_SVG_BASE, TEXT))
        .child(layer(LOGO_SVG_ACCENT, GPU))
        .child(layer(LOGO_SVG_DARK, PAGE_BG))
}

#[cfg(test)]
mod tests {
    use crate::{strings::Locale, theme::AMBER};

    #[test]
    fn the_cpu_model_stops_before_the_gpu_suffix() {
        assert_eq!(
            super::cpu_short("AMD RYZEN AI MAX+ 395 w/ Radeon 8060S"),
            "AMD RYZEN AI MAX+ 395"
        );
        assert_eq!(super::cpu_short("Plain Chip"), "Plain Chip");
    }

    #[test]
    fn the_version_note_turns_amber_when_an_update_waits() {
        let (value, note, color) =
            super::version_block(Some("0.21.0"), Some("0.23.4"), Locale::Russian);
        assert_eq!(value, "v0.21.0");
        assert_eq!(note, "есть 0.23.4");
        assert_eq!(color, AMBER);
    }

    #[test]
    fn the_version_note_stays_green_when_no_update_waits() {
        let (value, note, _) = super::version_block(Some("0.23.4"), None, Locale::Russian);
        assert_eq!(value, "v0.23.4");
        assert_eq!(note, "актуальная");
    }

    #[test]
    fn a_server_without_a_version_reads_as_the_em_dash() {
        let (value, note, _) = super::version_block(None, None, Locale::Russian);
        assert_eq!(value, "—");
        assert_eq!(note, "—");
    }
}
