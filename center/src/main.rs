// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The xenon command center: a GPUI window over the Halogen Flash state.

use std::{path::Path, sync::Arc, thread, time::Duration};

use gpui::{
    App, AppContext, AsyncApp, Bounds, Context, Entity, IntoElement, Pixels, Render, Window,
    WindowBounds, WindowOptions, div, font, prelude::*, px, size
};
use tokio::sync::mpsc;
use xenon_center::{
    actions, assets, kit_theme, poll,
    snapshot::{self, Snapshot},
    strings::{self, t},
    theme::{
        COLUMN_GAP, HEADER_HEIGHT, PAGE_PADDING, PANEL_PADDING, PANEL_RADIUS, Theme, UI_FONT,
        WINDOW_HEIGHT, WINDOW_WIDTH
    },
    views::{
        Columns, Scale, columns, compact_modes,
        confirm,
        hardware::{self, History},
        models, side, specialists,
        topbar::top_bar
    }
};

const POLL_INTERVAL: Duration = Duration::from_secs(1);

const STALE_DIM: f32 = 0.45;

/// The share of the body width the hardware column takes: the mockup's
/// first grid track (280 of the 1384 wide body).
const LEFT_SHARE: f32 = 280.0 / 1384.0;

/// The share of the body width the right column takes: the mockup's
/// last grid track (330 of the 1384 wide body).
const RIGHT_SHARE: f32 = 330.0 / 1384.0;

/// The gap between columns and panels, as a share of the window width:
/// the mockup's 12 gap over the 1440 wide page.
fn layout_gap(width: Pixels) -> Pixels {
    width * (f32::from(COLUMN_GAP) / 1440.0)
}

/// The page padding, as a share of the window width: the mockup's 16
/// padding over the 1440 wide page.
fn layout_pad(width: Pixels) -> Pixels {
    width * (f32::from(PAGE_PADDING) / 1440.0)
}

/// The header row height, as a share of the window height: the mockup's
/// 64 header over the 900 tall page.
fn layout_header(height: Pixels) -> Pixels {
    height * (f32::from(HEADER_HEIGHT) / 900.0)
}

#[derive(Default)]
struct CenterView {
    snapshot: Option<Arc<Snapshot>>,
    gpu_load: History,
    cpu_load: History
}

/// The placeholder panel the body shows while a column waits for its
/// content, drawn on the theme's panel ground.
fn placeholder(sc: Scale, theme: &Theme) -> gpui::Div {
    div()
        .flex_grow(1.0)
        .bg(theme.panel_bg)
        .border_1()
        .border_color(theme.panel_border)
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

/// The body row: the hardware column, the centre column, and the right
/// column, in the tier the window width asks for.
fn body_row(
    snapshot: &Snapshot,
    gpu_load: &History,
    cpu_load: &History,
    width: Pixels,
    height: Pixels,
    sc: Scale
) -> gpui::AnyElement {
    let (_, compact_h) = compact_modes(width, height);
    let gap = layout_gap(width);
    let pad = layout_pad(width);
    let inset = pad + pad + gap + gap;
    let body_width = (f32::from(width) - f32::from(inset)).max(0.0);
    let left_w = body_width * LEFT_SHARE;
    let right_w = body_width * RIGHT_SHARE;
    let hardware = div().flex().flex_col().child(hardware::hardware_column(
        snapshot,
        gpu_load,
        cpu_load,
        strings::locale(),
        compact_h,
        sc
    ));
    let center = div()
        .flex()
        .flex_col()
        .gap(gap)
        .flex_grow(1.0)
        .min_w(px(0.0))
        .min_h(px(0.0))
        .overflow_hidden()
        .child(models::models_panel(snapshot, sc))
        .child(specialists::specialists_panel(snapshot, sc));
    let right = div()
        .flex()
        .flex_col()
        .w(px(right_w))
        .overflow_hidden()
        .child(side::side_column(snapshot, sc));
    let row = div()
        .flex()
        .flex_row()
        .gap(gap)
        .flex_grow(1.0)
        .min_h(px(0.0));
    let tier = if actions::panels_forced() {
        Columns::Full
    } else {
        columns(width)
    };
    match tier {
        Columns::Full => row
            .child(hardware.w(px(left_w)))
            .child(center)
            .child(right)
            .into_any_element(),
        Columns::NoRight => row
            .child(hardware.w(px(left_w)))
            .child(center)
            .into_any_element(),
        Columns::LeftOnly => div()
            .flex()
            .flex_col()
            .gap(gap)
            .flex_grow(1.0)
            .min_w(px(0.0))
            .min_h(px(0.0))
            .overflow_hidden()
            .child(hardware.w_full())
            .child(center)
            .into_any_element()
    }
}

impl Render for CenterView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.bounds().size.width;
        let height = window.bounds().size.height;
        let sc = Scale::for_size(width, height);
        let theme = self
            .snapshot
            .as_ref()
            .map_or_else(Theme::live, |snapshot| snapshot.theme);
        let dim = if self.snapshot.is_some() {
            1.0
        } else {
            STALE_DIM
        };
        let header = self.snapshot.as_ref().map_or_else(
            || {
                div()
                    .h(layout_header(height))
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
                    .child(placeholder(sc, &theme))
                    .into_any_element()
            },
            |snapshot| body_row(snapshot, &self.gpu_load, &self.cpu_load, width, height, sc)
        );
        let confirm = confirm::confirm_strip(sc, &theme);
        div()
            .size_full()
            .bg(theme.page_bg)
            .font(font(UI_FONT))
            .flex()
            .flex_col()
            .gap(layout_gap(width))
            .p(layout_pad(width))
            .child(header)
            .children(confirm)
            .child(body)
    }
}

fn spawn_poll(view: Entity<CenterView>, cx: &App) {
    let (tx, mut rx) = mpsc::channel::<Arc<Snapshot>>(8);
    let handle = poll::spawn(
        POLL_INTERVAL,
        move |runtime| runtime.block_on(snapshot::build()),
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
                if let Some(busy) = latest.cpu_busy {
                    v.cpu_load.push(busy);
                }
                if !xenon::control::busy() {
                    actions::clear_pending();
                }
                v.snapshot = Some(latest);
                cx.notify();
            });
        }
    })
    .detach();
}

/// Whether one process slot is another running command center. The
/// process name decides, not the executable path: a rebuilt binary
/// leaves the old process pointing at a deleted file.
fn is_center_process(proc_root: &Path, pid: u32) -> bool {
    std::fs::read_to_string(proc_root.join(pid.to_string()).join("comm"))
        .is_ok_and(|comm| comm.trim() == "xenon-center")
}

/// The process ids of running command centers other than our own,
/// oldest slot numbers first.
fn foreign_pids(proc_root: &Path, me: u32) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir(proc_root) else {
        return vec![];
    };
    let mut pids: Vec<u32> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_string_lossy().parse::<u32>().ok())
        .filter(|pid| *pid != me && is_center_process(proc_root, *pid))
        .collect();
    pids.sort_unstable();
    pids
}

/// The wait the previous instance gets to close itself before the new
/// one forces the issue.
const REPLACE_WAIT: Duration = Duration::from_millis(100);
const REPLACE_ATTEMPTS: usize = 20;

/// Closes previously running command centers so the new instance
/// replaces them instead of standing beside them.
fn replace_previous_instance() {
    let me = std::process::id();
    let proc_root = Path::new("/proc");
    for _ in 0..REPLACE_ATTEMPTS {
        let foreign = foreign_pids(proc_root, me);
        if foreign.is_empty() {
            break;
        }
        for pid in &foreign {
            let _ = std::process::Command::new("kill")
                .arg(pid.to_string())
                .status();
        }
        thread::sleep(REPLACE_WAIT);
    }
    for pid in foreign_pids(proc_root, me) {
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status();
    }
}

fn main() {
    replace_previous_instance();
    gpui_platform::linux(gpui::WindowingModes::WAYLAND)
        .with_assets(assets::asset_source())
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            kit_theme::install(cx, &Theme::live());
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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::foreign_pids;

    #[test]
    fn the_proc_scan_finds_only_foreign_center_processes() {
        let root = std::env::temp_dir().join(format!("xenon-center-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let slots = [
            ("100", "xenon-center"),
            ("200", "sh"),
            ("300", "xenon-center"),
            ("not-a-pid", "xenon-center")
        ];
        for (slot, comm) in slots {
            let dir = root.join(slot);
            assert!(fs::create_dir_all(&dir).is_ok());
            assert!(fs::write(dir.join("comm"), format!("{comm}\n")).is_ok());
        }
        assert_eq!(foreign_pids(&root, 999), vec![100u32, 300]);
        assert_eq!(foreign_pids(&root, 100), vec![300]);
        assert!(fs::remove_dir_all(&root).is_ok());
    }
}
