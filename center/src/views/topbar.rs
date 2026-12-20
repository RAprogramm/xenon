// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The top bar: logo, title, status pill, version block, the four KPIs,
//! and the restart / run-stop buttons.

use gpui::{
    Div, FontWeight, IntoElement, ParentElement, Pixels, Rgba, SharedString, Styled, div, font,
    px, svg
};

use super::{Columns, Scale, columns};
use crate::{
    actions::{self, Action},
    assets::{LOGO_SVG_ACCENT, LOGO_SVG_BASE, LOGO_SVG_DARK},
    snapshot::Snapshot,
    strings::{self, Locale, t_in},
    theme::{
        AMBER, GPU, GREEN, HEADER_HEIGHT, KPI_SIZE, LOGO_SIZE, MONO_FONT, MONO_SIZE, MUTED,
        PAGE_BG, PANEL_BG, PANEL_BORDER, PANEL_PADDING, PANEL_RADIUS, PILL_OFF_BG, PILL_OFF_DOT,
        PILL_ON_BG, PILL_RADIUS, SUBTITLE_SIZE, TEXT, TITLE_SIZE, TOGGLE_ON_BG, UI_FONT
    },
    widgets::{Lb, PressedButton}
};

/// The CPU model without the GPU suffix: the subtitle keeps the chip
/// name whole, so the ellipsis never lands inside the suffix.
fn cpu_short(model: &str) -> &str {
    model.split(" w/").next().unwrap_or(model)
}

/// Rounds a value to a number of decimal places the way the mockup's
/// script does, then swaps the decimal point for a comma.
pub(crate) fn fmt(value: f64, decimals: usize) -> String {
    let factor = 10f64.powi(i32::try_from(decimals).unwrap_or(i32::MAX));
    format!("{:.*}", decimals, (value * factor).round() / factor).replace('.', ",")
}

/// One KPI value: the rounded number, or the em dash when the server
/// carries none.
fn kpi_value(value: Option<f64>, locale: Locale) -> String {
    value.map_or_else(|| t_in("value.missing", locale), |v| fmt(v, 0))
}

/// The in-flight / queued pair, or the em dash when the server carries
/// neither counter.
fn kpi_pair(in_flight: Option<u32>, queued: Option<u32>, locale: Locale) -> String {
    match (in_flight, queued) {
        (Some(a), Some(b)) => format!("{a} / {b}"),
        _ => t_in("value.missing", locale)
    }
}

/// The version column's three facts: the `v{version}` value, the freshness
/// note, and the colour the note draws in — amber while an update waits,
/// green when current, muted when the server names no version.
fn version_block(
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

/// One KPI column: the caps label, the big value, and the small unit
/// beside it on the same baseline. The minimum width holds the column
/// open on the wide layout; compact windows let it sit at its content.
/// The value carries a fixed minimum width of its own, so the unit and
/// every sibling stay put when the number gains or loses a digit.
fn kpi_block(label: &str, value: &str, unit: &str, min: Pixels, sc: Scale) -> Div {
    let value = SharedString::from(value);
    let unit = SharedString::from(unit);
    div()
        .flex()
        .flex_col()
        .gap(sc.px(1.0))
        .min_w(min)
        .child(Lb::new(label))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(sc.px(4.0))
                .child(
                    div()
                        .font(font(MONO_FONT))
                        .text_size(sc.txt(f32::from(KPI_SIZE)))
                        .font_weight(FontWeight::BOLD)
                        .text_color(TEXT)
                        .whitespace_nowrap()
                        .min_w(sc.px(70.0))
                        .child(value)
                )
                .child(
                    div()
                        .font(font(MONO_FONT))
                        .text_size(sc.txt(f32::from(MONO_SIZE)))
                        .text_color(MUTED)
                        .whitespace_nowrap()
                        .child(unit)
                )
        )
}

/// The status pill: a state dot and the running / stopped text.
fn status_pill(running: bool, locale: Locale, sc: Scale) -> Div {
    let (bg, dot, text) = if running {
        (PILL_ON_BG, GREEN, t_in("status.running", locale))
    } else {
        (PILL_OFF_BG, PILL_OFF_DOT, t_in("status.stopped", locale))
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
fn version_column(value: &str, note: &str, note_color: Rgba, locale: Locale, sc: Scale) -> Div {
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
fn title_column(subtitle: Option<&str>, locale: Locale, sc: Scale) -> Div {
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
fn logo(sc: Scale) -> Div {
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

/// The chip that names the panels a narrow window drops and brings them
/// back in one click, so no region of the page hides out of sight.
fn hidden_panels_button(forced: bool, locale: Locale, sc: Scale) -> PressedButton {
    let (label, active) = if forced {
        (t_in("topbar.forced.fit", locale), false)
    } else {
        (t_in("topbar.hidden.right", locale), true)
    };
    PressedButton::new(label)
        .active(active)
        .accent(GPU)
        .on_bg(TOGGLE_ON_BG)
        .on_fg(TEXT)
        .size(sc.txt(12.0))
        .weight(FontWeight::SEMIBOLD)
        .pad_x(sc.px(10.0))
        .on_click(|_, _, _| {
            actions::toggle_panels();
        })
}

/// The lifecycle button pair: restart, then run or stop depending on
/// whether the server carries a model.
fn lifecycle_buttons(s: &Snapshot, locale: Locale, sc: Scale) -> Div {
    let running = s.status.model.is_some();
    let active = s
        .fleet
        .iter()
        .find(|model| model.active)
        .map(|model| model.name.clone());
    let run_stop = if running {
        PressedButton::new(t_in("action.stop", locale))
            .size(sc.txt(14.0))
            .weight(FontWeight::BOLD)
            .pad_x(sc.px(18.0))
            .on_click(|_, _, _| {
                actions::run(Action::Stop);
            })
    } else {
        PressedButton::new(t_in("action.run", locale))
            .active(true)
            .accent(GPU)
            .on_bg(GPU)
            .on_fg(PAGE_BG)
            .size(sc.txt(14.0))
            .weight(FontWeight::BOLD)
            .pad_x(sc.px(18.0))
            .on_click(move |_, _, _| {
                actions::run(Action::Switch(active.clone()));
            })
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(sc.px(8.0))
        .child(
            PressedButton::new(t_in("action.restart", locale))
                .size(sc.txt(14.0))
                .weight(FontWeight::SEMIBOLD)
                .pad_x(sc.px(16.0))
                .on_click(|_, _, _| {
                    actions::run(Action::Restart);
                })
        )
        .child(run_stop)
}

/// The KPI column group: decode, prefill, in-flight, and — when the bar
/// has the width for it — the cache share.
fn kpi_group(s: &Snapshot, compact: bool, locale: Locale, sc: Scale) -> Div {
    let kpi_min = if compact { px(0.0) } else { sc.px(92.0) };
    let mut group = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(sc.px(18.0))
        .child(kpi_block(
            &t_in("kpi.decode", locale),
            &kpi_value(s.kpis.decode, locale),
            &t_in("unit.tok_s", locale),
            kpi_min,
            sc
        ))
        .child(kpi_block(
            &t_in("kpi.prefill", locale),
            &kpi_value(s.kpis.prefill, locale),
            &t_in("unit.tok_s", locale),
            kpi_min,
            sc
        ))
        .child(kpi_block(
            &t_in("kpi.inflight", locale),
            &kpi_pair(s.kpis.in_flight, s.kpis.queued, locale),
            &t_in("unit.queue", locale),
            kpi_min,
            sc
        ));
    if !compact {
        group = group.child(kpi_block(
            &t_in("kpi.cache", locale),
            &kpi_value(s.kpis.cache_hit, locale),
            &t_in("unit.pct", locale),
            kpi_min,
            sc
        ));
    }
    group
}

/// The top bar of the command center: the identity block, the status
/// pill, the version column, the KPIs, and the two lifecycle buttons,
/// all from one snapshot.
///
/// Under `COMPACT_WIDTH` the bar adapts to the window: the secondary
/// facts drop and the spacing tightens, so the buttons never leave the
/// window. Every metric scales with the density the window asks for.
#[must_use]
pub fn top_bar(s: &Snapshot, width: Pixels, sc: Scale) -> impl IntoElement {
    let locale = strings::locale();
    let compact = width < super::COMPACT_WIDTH;
    let running = s.status.model.is_some();
    let (version, note, note_color) = version_block(
        s.status.version.as_deref(),
        s.status.update_hint.as_deref(),
        locale
    );
    let subtitle = (!compact).then(|| {
        format!(
            "{} · {} · {} {}",
            t_in("subtitle.product", locale),
            cpu_short(&s.machine.cpu.model),
            fmt(s.mem.total_gib, 0),
            t_in("unit.gib", locale)
        )
    });
    let mut bar = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(if compact { sc.px(10.0) } else { sc.px(16.0) })
        .h(sc.px(f32::from(HEADER_HEIGHT)))
        .px(sc.px(f32::from(PANEL_PADDING)))
        .bg(PANEL_BG)
        .border_1()
        .border_color(PANEL_BORDER)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap(sc.px(10.0))
                .min_w(px(0.0))
                .child(logo(sc))
                .child(title_column(subtitle.as_deref(), locale, sc))
        )
        .child(status_pill(running, locale, sc));
    if !compact {
        bar = bar.child(version_column(&version, &note, note_color, locale, sc));
    }
    bar = bar
        .child(div().flex_grow(1.0))
        .child(kpi_group(s, compact, locale, sc));
    let tier = columns(width);
    if tier != Columns::Full && (tier == Columns::NoRight || actions::panels_forced()) {
        bar = bar.child(hidden_panels_button(actions::panels_forced(), locale, sc));
    }
    bar.child(lifecycle_buttons(s, locale, sc))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_cpu_model_stops_before_the_gpu_suffix() {
        assert_eq!(
            super::cpu_short("AMD RYZEN AI MAX+ 395 w/ Radeon 8060S"),
            "AMD RYZEN AI MAX+ 395"
        );
        assert_eq!(super::cpu_short("Plain Chip"), "Plain Chip");
    }
    use crate::{strings::Locale, theme::AMBER};

    #[test]
    fn the_comma_separator_replaces_the_dot() {
        assert_eq!(super::fmt(0.75, 1), "0,8");
        assert_eq!(super::fmt(127.5, 0), "128");
        assert_eq!(super::fmt(70.0, 0), "70");
    }

    #[test]
    fn a_missing_kpi_reads_as_the_em_dash() {
        assert_eq!(super::kpi_value(None, Locale::Russian), "—");
        assert_eq!(super::kpi_value(Some(70.0), Locale::Russian), "70");
    }

    #[test]
    fn the_queue_pair_joins_both_counters() {
        assert_eq!(super::kpi_pair(Some(3), Some(1), Locale::Russian), "3 / 1");
        assert_eq!(super::kpi_pair(None, None, Locale::Russian), "—");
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
