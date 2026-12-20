// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The top bar: logo, title, status pill, version block, the four KPIs,
//! and the restart / run-stop buttons.

use gpui::{IntoElement, ParentElement, Pixels, Styled, div, px};

use super::{Columns, Scale, columns};
use crate::{
    actions,
    snapshot::Snapshot,
    strings::{self, t_in},
    theme::{HEADER_HEIGHT, PANEL_PADDING, PANEL_RADIUS}
};

pub mod controls;
pub mod identity;
pub mod kpis;

use controls::{hidden_panels_button, lifecycle_buttons};
use identity::{cpu_short, logo, status_pill, title_column, version_block, version_column};
use kpis::kpi_group;

/// Rounds a value to a number of decimal places the way the mockup's
/// script does, then swaps the decimal point for a comma.
pub(crate) fn fmt(value: f64, decimals: usize) -> String {
    let factor = 10f64.powi(i32::try_from(decimals).unwrap_or(i32::MAX));
    format!("{:.*}", decimals, (value * factor).round() / factor).replace('.', ",")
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
    let th = s.theme;
    let compact = width < super::COMPACT_WIDTH;
    let running = s.status.model.is_some();
    let (version, note, note_color) = version_block(
        s.status.version.as_deref(),
        s.status.update_hint.as_deref(),
        locale,
        &th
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
        .bg(th.panel_bg)
        .border_1()
        .border_color(th.panel_border)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap(sc.px(10.0))
                .min_w(px(0.0))
                .child(logo(sc, &th))
                .child(title_column(subtitle.as_deref(), locale, sc, &th))
        )
        .child(status_pill(
            running,
            xenon::control::busy(),
            locale,
            sc,
            &th
        ));
    if !compact {
        bar = bar.child(version_column(&version, &note, note_color, locale, sc, &th));
    }
    bar = bar
        .child(div().flex_grow(1.0))
        .child(kpi_group(s, compact, locale, sc));
    let tier = columns(width);
    if tier != Columns::Full && (tier == Columns::NoRight || actions::panels_forced()) {
        bar = bar.child(hidden_panels_button(
            actions::panels_forced(),
            locale,
            sc,
            &th
        ));
    }
    bar.child(lifecycle_buttons(s, locale, sc))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_comma_separator_replaces_the_dot() {
        assert_eq!(super::fmt(0.75, 1), "0,8");
        assert_eq!(super::fmt(127.5, 0), "128");
        assert_eq!(super::fmt(70.0, 0), "70");
    }
}
