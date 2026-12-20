// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The API panel: the eight endpoint rows and their liveness dots.

use gpui::{Div, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, font, px};

use crate::{
    snapshot::Snapshot,
    strings::{locale, t_in},
    theme::{MONO_FONT, PANEL_PADDING, PANEL_RADIUS, Theme},
    views::Scale,
    widgets::Lb
};

/// One endpoint row: the state dot, the endpoint string, and the rate.
/// The rate reads «—» until the windowed counters land in the snapshot.
fn endpoint_row(ep: &str, live: bool, sc: Scale, theme: &Theme) -> Div {
    let (dot, fg) = if live {
        (theme.green, theme.text)
    } else {
        (theme.border_btn, theme.dim)
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(sc.px(8.0))
        .h(sc.px(24.0))
        .child(
            div()
                .size(sc.px(8.0))
                .rounded(sc.px(4.0))
                .bg(dot)
                .flex_none()
        )
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .text_color(fg)
                .flex_grow(1.0)
                .min_w(px(0.0))
                .whitespace_nowrap()
                .text_ellipsis()
                .overflow_hidden()
                .child(SharedString::from(ep))
        )
        .child(
            div()
                .font(font(MONO_FONT))
                .text_size(sc.txt(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(fg)
                .child(SharedString::from(t_in("value.missing", locale())))
        )
}

/// The eight endpoints the API answers on, in the mockup's order.
const ENDPOINTS: [&str; 8] = [
    "/v1/chat · messages · responses",
    "/v1/embeddings",
    "/v1/rerank",
    "/v1/moderations",
    "/v1/systemone",
    "/v1/audio/transcriptions",
    "/v1/audio/speech",
    "/v1/images/generations"
];

/// The API panel: the header pair and the eight endpoint rows. The main
/// endpoint is live while the server runs; the specialist endpoints are
/// live while their sidecar stays resident.
#[must_use]
pub fn api_panel(s: &Snapshot, sc: Scale) -> impl IntoElement {
    let th = s.theme;
    let running = s.status.model.is_some();
    let sidecars: Vec<&str> = s.status.npu_sidecars.iter().map(String::as_str).collect();
    let live = [
        running,
        sidecar_live(&sidecars, "embedding"),
        sidecar_live(&sidecars, "rerank"),
        sidecar_live(&sidecars, "guard"),
        sidecar_live(&sidecars, "decide"),
        sidecar_live(&sidecars, "asr"),
        sidecar_live(&sidecars, "tts"),
        sidecar_live(&sidecars, "image")
    ];
    div()
        .flex()
        .flex_col()
        .gap(sc.px(3.0))
        .bg(th.panel_bg)
        .border_1()
        .border_color(th.panel_border)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_baseline()
                .child(Lb::new(t_in("api.title", locale()), th.muted))
                .child(Lb::new(t_in("api.rate", locale()), th.muted))
        )
        .children(
            ENDPOINTS
                .iter()
                .zip(live)
                .map(|(ep, is_live)| endpoint_row(ep, is_live, sc, &th))
        )
}

/// Whether any resident sidecar name carries the task fragment.
fn sidecar_live(sidecars: &[&str], fragment: &str) -> bool {
    sidecars
        .iter()
        .any(|name| name.to_ascii_lowercase().contains(fragment))
}
