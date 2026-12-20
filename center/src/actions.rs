// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The window's own state: the panel column the user forced open, the
//! update rows they took care of, the model a switch heads for, and the
//! thread a click hands its command to.
//!
//! Commands themselves live in the shared control layer: every click
//! builds one [`xenon::control::Command`] and hands it to [`run`], so the
//! window, the MCP server, and the CLI move the same surface.

use std::{
    collections::HashSet,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering}
    },
    thread
};

use xenon::control::{self, Command};

/// Whether the user pressed the update button on this row.
#[must_use]
pub fn update_done(id: &str) -> bool {
    UPDATES_DONE.lock().is_ok_and(|done| done.contains(id))
}

/// The updates the user pressed «update» on, so the panel can show them
/// as taken care of the way the mockup marks them.
static UPDATES_DONE: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

/// Mark one update row as taken care of.
pub fn mark_update_done(id: &str) {
    if let Ok(mut done) = UPDATES_DONE.lock() {
        done.insert(id.to_string());
    }
}

/// The model a switch heads for, held from the click until the switch
/// ends, so the panel can ring the card it is about to serve.
static PENDING: Mutex<Option<String>> = Mutex::new(None);

/// Notes the model the click under it heads for.
pub fn note_pending(model: &str) {
    if let Ok(mut pending) = PENDING.lock() {
        *pending = Some(model.to_string());
    }
}

/// The model the pending switch heads for.
#[must_use]
pub fn pending() -> Option<String> {
    PENDING.lock().ok().and_then(|pending| pending.clone())
}

/// Clears the pending marker once no switch runs.
pub fn clear_pending() {
    if let Ok(mut pending) = PENDING.lock() {
        *pending = None;
    }
}

/// The NPU model list as one comma-separated config value, names sorted
/// so the written line never reshuffles between two clicks.
#[must_use]
pub fn join_npu<S: std::hash::BuildHasher>(names: &HashSet<String, S>) -> String {
    let mut sorted: Vec<&str> = names.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    sorted.join(",")
}

/// The NPU model list read back from its config value.
#[must_use]
pub fn split_npu(value: &str) -> HashSet<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect()
}

/// Whether the window forces every column open at a width that would
/// otherwise drop the right one.
static FORCE_FULL: AtomicBool = AtomicBool::new(false);

/// Whether the user forced every column open.
#[must_use]
pub fn panels_forced() -> bool {
    FORCE_FULL.load(Ordering::Acquire)
}

/// Flip the forced-column state and return the state it took.
pub fn toggle_panels() -> bool {
    let next = !FORCE_FULL.load(Ordering::Acquire);
    FORCE_FULL.store(next, Ordering::Release);
    next
}

/// Hands one command to the control layer on a thread of its own, away
/// from the render loop and from the poll thread.
///
/// A click while another command still runs is refused: the executor
/// serialises, and the UI disables its buttons, so a double click never
/// queues a second run. Returns whether the command was accepted.
#[must_use]
pub fn run(command: Command) -> bool {
    if control::busy() {
        return false;
    }
    thread::spawn(move || control::apply(&command));
    true
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering}
        }
    };

    use super::{
        clear_pending, join_npu, note_pending, panels_forced, pending, run, split_npu,
        toggle_panels
    };

    #[test]
    fn a_command_during_a_running_one_is_refused() {
        let refused = Arc::new(AtomicBool::new(false));
        let refused_inside = Arc::clone(&refused);
        let _ = xenon::control::run_serialized(
            &xenon::control::Command::Navigate("test".to_string()),
            |_: &xenon::control::Command| {
                refused_inside.store(
                    !run(xenon::control::Command::Navigate("nested".to_string())),
                    Ordering::Release
                );
                Ok(())
            }
        );
        assert!(
            refused.load(Ordering::Acquire),
            "a nested click while busy is refused"
        );
        assert!(
            run(xenon::control::Command::Navigate("idle".to_string())),
            "a click once idle is accepted"
        );
    }

    #[test]
    fn the_npu_list_round_trips_through_one_config_value() {
        let mut names = HashSet::from(["a".to_string(), "b".to_string()]);
        let value = join_npu(&names);
        assert_eq!(value, "a,b");
        names = split_npu(&value);
        assert_eq!(names.len(), 2);
        assert!(names.contains("a"));
        assert!(names.contains("b"));
    }

    #[test]
    fn the_panel_toggle_flips_the_forced_column_state() {
        let start = panels_forced();
        let flipped = toggle_panels();
        assert_ne!(start, flipped);
        assert_eq!(panels_forced(), flipped);
        assert_ne!(flipped, toggle_panels());
    }

    #[test]
    fn an_empty_npu_list_reads_back_as_no_models() {
        let names = split_npu("");
        assert!(names.is_empty());
        let names = split_npu(" , ");
        assert!(names.is_empty());
    }

    #[test]
    fn the_pending_marker_holds_the_model_a_switch_heads_for() {
        clear_pending();
        assert_eq!(pending(), None);
        note_pending("qwen3.5-2b");
        assert_eq!(pending(), Some("qwen3.5-2b".to_string()));
        clear_pending();
        assert_eq!(pending(), None);
    }
}
