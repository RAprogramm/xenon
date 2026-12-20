// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The xenon command center: a GPUI window over the Halogen Flash state.

use std::{sync::Arc, time::Duration};

use gpui::{
    App, AppContext, AsyncApp, Bounds, Context, Entity, IntoElement, Render, Window, WindowBounds,
    WindowOptions, div, font, prelude::*, px, size
};
use tokio::sync::mpsc;
use xenon::config::load_machine_settings;
use xenon_center::{
    assets, poll,
    snapshot::{self, Snapshot},
    strings::{self, t},
    theme::{
        COLUMN_GAP, HEADER_HEIGHT, PAGE_BG, PAGE_PADDING, PANEL_BG, PANEL_BORDER, PANEL_PADDING,
        PANEL_RADIUS, UI_FONT, WINDOW_HEIGHT, WINDOW_WIDTH
    },
    views::{
        Columns, Scale, columns, compact_modes,
        hardware::{self, History},
        topbar::top_bar
    }
};

const POLL_INTERVAL: Duration = Duration::from_secs(1);

const STALE_DIM: f32 = 0.45;

/// The share of the body width the hardware column takes, as a ratio of
/// the design's three columns (280 : 774 : 330).
const LEFT_SHARE: f32 = 280.0 / 1384.0;

/// The share of the body width the right column takes.
const RIGHT_SHARE: f32 = 330.0 / 1384.0;

#[derive(Default)]
struct CenterView {
    snapshot: Option<Arc<Snapshot>>,
    gpu_load: History
}

/// The placeholder panel the body shows while a column waits for its
/// content.
fn placeholder(sc: Scale) -> gpui::Div {
    div()
        .flex_grow(1.0)
        .bg(PANEL_BG)
        .border_1()
        .border_color(PANEL_BORDER)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
}

/// The busy share of the graphics card, read on the poll tick and fed
/// into the GPU load history.
fn gpu_busy() -> Option<f64> {
    fleet_models::telemetry::first_device()
        .map(|device| fleet_models::telemetry::read(&device))
        .and_then(|telemetry| telemetry.gpu)
        .and_then(|gpu| gpu.busy)
}

impl Render for CenterView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.bounds().size.width;
        let height = window.bounds().size.height;
        let sc = Scale::for_size(width, height);
        let dim = if self.snapshot.is_some() {
            1.0
        } else {
            STALE_DIM
        };
        let header = self.snapshot.as_ref().map_or_else(
            || {
                div()
                    .h(sc.px(f32::from(HEADER_HEIGHT)))
                    .opacity(STALE_DIM)
                    .into_any_element()
            },
            |snapshot| div().child(top_bar(snapshot, width, sc)).into_any_element()
        );
        let body = self.snapshot.as_ref().map_or_else(
            || {
                div()
                    .opacity(dim)
                    .flex_grow(1.0)
                    .min_h(px(0.0))
                    .child(placeholder(sc))
                    .into_any_element()
            },
            |snapshot| {
                let (_, compact_h) = compact_modes(width, height);
                let gap = sc.px(f32::from(COLUMN_GAP));
                let columns = columns(width);
                let pad = sc.px(f32::from(PAGE_PADDING));
                let inset = pad + pad + gap + gap;
                let body_width = (f32::from(width) - f32::from(inset)).max(0.0);
                let left_w = sc.px(body_width * LEFT_SHARE);
                let right_w = sc.px(body_width * RIGHT_SHARE);
                let hardware =
                    div()
                        .flex()
                        .flex_col()
                        .min_w(left_w)
                        .child(hardware::hardware_column(
                            snapshot,
                            &self.gpu_load,
                            strings::locale(),
                            compact_h,
                            sc
                        ));
                match columns {
                    Columns::Full => div()
                        .flex()
                        .flex_row()
                        .gap(gap)
                        .flex_grow(1.0)
                        .min_h(px(0.0))
                        .child(hardware)
                        .child(placeholder(sc))
                        .child(div().min_w(right_w).child(placeholder(sc)))
                        .into_any_element(),
                    Columns::NoRight => div()
                        .flex()
                        .flex_row()
                        .gap(gap)
                        .flex_grow(1.0)
                        .min_h(px(0.0))
                        .child(hardware)
                        .child(placeholder(sc))
                        .into_any_element(),
                    Columns::LeftOnly => div()
                        .flex()
                        .flex_row()
                        .gap(gap)
                        .flex_grow(1.0)
                        .min_h(px(0.0))
                        .child(hardware)
                        .into_any_element()
                }
            }
        );
        div()
            .size_full()
            .bg(PAGE_BG)
            .font(font(UI_FONT))
            .flex()
            .flex_col()
            .gap(sc.px(f32::from(COLUMN_GAP)))
            .p(sc.px(f32::from(PAGE_PADDING)))
            .child(header)
            .child(body)
    }
}

fn spawn_poll(view: Entity<CenterView>, cx: &App) {
    let config = load_machine_settings().unwrap_or_default();
    let (tx, mut rx) = mpsc::channel::<Arc<Snapshot>>(8);
    let handle = poll::spawn(
        POLL_INTERVAL,
        move |runtime| runtime.block_on(snapshot::build(&config)),
        tx
    );
    drop(handle);
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            let Some(snapshot) = rx.recv().await else {
                break;
            };
            let mut latest = snapshot;
            while let Ok(newer) = rx.try_recv() {
                latest = newer;
            }
            cx.update_entity(&view, move |v, cx| {
                if let Some(busy) = gpu_busy() {
                    v.gpu_load.push(busy);
                }
                v.snapshot = Some(latest);
                cx.notify();
            });
        }
    })
    .detach();
}

fn main() {
    gpui_platform::linux(gpui::WindowingModes::WAYLAND)
        .with_assets(assets::asset_source())
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            if let Err(error) = cx.text_system().add_fonts(assets::font_bytes()) {
                eprintln!(
                    "Bundled fonts failed to load. Text falls back to system fonts. {error}"
                );
            }
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(WINDOW_WIDTH, WINDOW_HEIGHT),
                        cx
                    ))),
                    ..Default::default()
                },
                |window, cx| {
                    window.set_window_title(&t("app.window_title"));
                    let view = cx.new(|_| CenterView::default());
                    spawn_poll(view.clone(), cx);
                    view
                }
            )
            .detach();
        });
}
