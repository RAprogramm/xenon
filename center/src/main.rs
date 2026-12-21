// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The xenon command center launcher: one GPUI window over the state the
//! library's [`app`] module owns.

use std::{path::Path, thread, time::Duration};

use gpui::{App, AppContext as _, Bounds, WindowBounds, WindowOptions, size};
use tokio::sync::mpsc;
use xenon_center::{
    app, assets, kit_theme,
    strings::t,
    theme::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, WINDOW_HEIGHT, WINDOW_WIDTH}
};

/// The wait the previous instance gets to close itself before the new
/// one forces the issue.
const REPLACE_WAIT: Duration = Duration::from_millis(100);
const REPLACE_ATTEMPTS: usize = 20;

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
            kit_theme::install(cx, &xenon_center::theme::Theme::live());
            if let Err(error) = cx.text_system().add_fonts(assets::font_bytes()) {
                eprintln!(
                    "Bundled fonts failed to load. Text falls back to system fonts. {error}"
                );
            }
            let (events, receiver) = mpsc::channel(app::EVENT_CHANNEL);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(WINDOW_WIDTH, WINDOW_HEIGHT),
                        cx
                    ))),
                    window_min_size: Some(size(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT)),
                    ..Default::default()
                },
                |window, cx| {
                    window.set_window_title(&t("app.window_title"));
                    let view = cx.new(|_| app::CenterView::new(events.clone()));
                    app::start(view.clone(), events, receiver, cx);
                    view
                }
            )
            .detach();
        });
}

#[cfg(test)]
mod tests {
    use std::{env::temp_dir, fs};

    use super::foreign_pids;

    #[test]
    fn the_proc_scan_finds_only_foreign_center_processes() {
        let root = temp_dir().join(format!("xenon-center-test-{}", std::process::id()));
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
