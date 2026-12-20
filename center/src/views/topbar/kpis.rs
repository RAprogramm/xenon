// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The KPI side of the top bar: the decode, prefill, queue, and cache
//! columns.

use gpui::{Div, FontWeight, ParentElement, Pixels, SharedString, Styled, div, font, px};

use crate::{
    snapshot::Snapshot,
    strings::{Locale, t_in},
    theme::{KPI_SIZE, MONO_FONT, MONO_SIZE, Theme},
    views::{Scale, topbar::fmt},
    widgets::Lb
};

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

/// One KPI column: the caps label, the big value, and the small unit
/// beside it on the same baseline. The minimum width holds the column
/// open on the wide layout; compact windows let it sit at its content.
/// The value carries a fixed minimum width of its own, so the unit and
/// every sibling stay put when the number gains or loses a digit.
fn kpi_block(label: &str, value: &str, unit: &str, min: Pixels, sc: Scale, theme: &Theme) -> Div {
    let value = SharedString::from(value);
    let unit = SharedString::from(unit);
    div()
        .flex()
        .flex_col()
        .gap(sc.px(1.0))
        .min_w(min)
        .child(Lb::new(label, theme.muted))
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
                        .text_color(theme.text)
                        .whitespace_nowrap()
                        .min_w(sc.px(70.0))
                        .child(value)
                )
                .child(
                    div()
                        .font(font(MONO_FONT))
                        .text_size(sc.txt(f32::from(MONO_SIZE)))
                        .text_color(theme.muted)
                        .whitespace_nowrap()
                        .child(unit)
                )
        )
}

/// The KPI column group: decode, prefill, in-flight, and — when the bar
/// has the width for it — the cache share.
pub(super) fn kpi_group(s: &Snapshot, compact: bool, locale: Locale, sc: Scale) -> Div {
    let th = s.theme;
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
            sc,
            &th
        ))
        .child(kpi_block(
            &t_in("kpi.prefill", locale),
            &kpi_value(s.kpis.prefill, locale),
            &t_in("unit.tok_s", locale),
            kpi_min,
            sc,
            &th
        ))
        .child(kpi_block(
            &t_in("kpi.inflight", locale),
            &kpi_pair(s.kpis.in_flight, s.kpis.queued, locale),
            &t_in("unit.queue", locale),
            kpi_min,
            sc,
            &th
        ));
    if !compact {
        group = group.child(kpi_block(
            &t_in("kpi.cache", locale),
            &kpi_value(s.kpis.cache_hit, locale),
            &t_in("unit.pct", locale),
            kpi_min,
            sc,
            &th
        ));
    }
    group
}

#[cfg(test)]
mod tests {
    use crate::strings::Locale;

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
}
