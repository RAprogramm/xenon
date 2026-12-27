// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Xenon status: the bar item, the panel and the desktop widget that show
//! the server status and the log tail. The data lives in two plain files the
//! `xenon widget` command writes; the plugin reads them through the
//! `files.read` capability, so the person grants the folder once in Studio.

#![allow(
    clippy::same_length_and_capacity,
    reason = "the lint fires inside the wit-bindgen generated bindings, \
              which are not ours to restyle"
)]

mod files;
mod format;
mod pipeline;
mod state;
mod tree;
mod views;

wit_bindgen::generate!({ world: "plugin", path: "wit" });

use files::Status;
use mandara::plugin::{
    host, storage,
    ui::{self, Surface, Value}
};
use pipeline::{choose_folder, fail, handle_reply, kick, refresh_now};
use state::{STATE, interval_ms, tab_name, tab_of, with};
use views::{PANEL_BODY_PX, bar::bar, desktop::desktop, panel::panel};

/// The features this plugin uses (`negotiate`).
const FEATURES: &[&str] = &["ui.layout", "ui.choice", "ui.grid", "broker", "files.read"];

// ── The plugin ───────────────────────────────────────────────────────────

struct Plugin;

impl Guest for Plugin {
    fn negotiate(_host: mandara::plugin::platform::HostInfo) -> Vec<String> {
        FEATURES
            .iter()
            .map(|feature| (*feature).to_string())
            .collect()
    }

    fn init() -> Result<(), String> {
        if let Some(text) = storage::get("status") {
            let status = Status::parse(&text);
            with(|s| s.status = Some(status));
        }
        if let Some(text) = storage::get("log") {
            with(|s| s.log = text);
        }
        if let Some(tab) = storage::get("tab") {
            let tab = tab_of(&tab);
            with(|s| s.tab = tab);
        }
        Ok(())
    }

    fn refresh_ms() -> u32 {
        interval_ms()
    }

    fn render(_theme: Palette, context: ui::Context) -> Option<ui::View> {
        kick();
        STATE.with(|state| {
            let s = state.borrow();
            match context.surface {
                Surface::Bar => Some(bar(&s)),
                Surface::Panel => Some(panel(&s, PANEL_BODY_PX)),
                Surface::Desktop if context.outlet == "status" => Some(desktop(&s, &context)),
                _ => None
            }
        })
    }

    fn on_event(event: ui::Event) {
        host::log(&format!(
            "event: node={} action={}",
            event.node, event.action
        ));
        match (event.action.as_str(), event.value) {
            (_, Value::Replies(replies)) => {
                for reply in replies {
                    if with(|s| s.pending) == Some(reply.id) {
                        match reply.outcome {
                            Ok(body) => handle_reply(&body),
                            Err(why) => fail(&why)
                        }
                    }
                }
            }
            ("choose", Value::Activate) => {
                if let Err(why) = choose_folder() {
                    fail(&why);
                }
            }
            ("widget-tab", Value::Choice(choice)) => {
                let tab = tab_of(&choice);
                with(|s| s.tab = tab);
                let _ = storage::set("tab", tab_name(tab));
            }
            ("panel-tab", Value::Choice(choice)) => {
                let tab = tab_of(&choice);
                with(|s| s.panel_tab = tab);
            }
            ("refresh", Value::Activate) => refresh_now(),
            (_, Value::Command(words)) => {
                if words.first().map(String::as_str) == Some("choose-folder")
                    && let Err(why) = choose_folder()
                {
                    fail(&why);
                }
            }
            _ => {}
        }
    }

    fn launcher_query(_provider: String, _query: String, _limit: u32) -> Vec<ui::Hit> {
        Vec::new()
    }

    fn on_call(_caller: String, operation: String, _payload: String) -> Result<String, String> {
        Err(format!("no operation {operation}"))
    }
}

export!(Plugin);

/// Runs `f` with a fixed host clock, so a view that builds the footer can
/// call the host's clock import off the wasm target.
#[cfg(test)]
pub(crate) fn with_host_clock<R>(f: impl FnOnce() -> R) -> R {
    use core::ptr::NonNull;
    unsafe extern "C" fn host_now() -> u64 {
        1_700_000_000_000
    }
    unsafe {
        wit_bindgen::rt::register_import_resolver(|_module, name| {
            if name == "now-unix-ms" {
                NonNull::new(host_now as *mut ())
            } else {
                None
            }
        });
    }
    f()
}
