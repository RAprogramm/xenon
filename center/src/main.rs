// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The xenon command center: a GPUI window over the Halogen Flash state.

use gpui::{
    App, AppContext, Bounds, Context, IntoElement, Render, Window, WindowBounds, WindowOptions,
    div, font, prelude::*, px, size
};
use xenon_center::{
    assets,
    theme::{
        LEFT_COLUMN, PAGE_BG, PANEL_BG, PANEL_BORDER, PANEL_PADDING, PANEL_RADIUS, UI_FONT,
        WINDOW_HEIGHT, WINDOW_WIDTH
    }
};

const WINDOW_TITLE: &str = "Xenon — командный центр";

struct CenterView;

impl Render for CenterView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(PAGE_BG).font(font(UI_FONT)).child(
            div()
                .bg(PANEL_BG)
                .border_1()
                .border_color(PANEL_BORDER)
                .rounded(PANEL_RADIUS)
                .p(PANEL_PADDING)
                .m(px(48.0))
                .w(LEFT_COLUMN)
                .h(px(180.0))
        )
    }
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
                    window.set_window_title(WINDOW_TITLE);
                    cx.new(|_| CenterView)
                }
            )
            .detach();
        });
}
