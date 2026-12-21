// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The window's own state: the panel column the user forced open, the
//! update rows they took care of, and the model a switch heads for.
//!
//! Config clicks queue their changes here for the confirmation strip
//! instead of writing at once.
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

/// One config change the queue holds, waiting for the confirmation
/// strip to be answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingChange {
    /// The config key the change writes. A second change on the same
    /// key replaces the first instead of stacking.
    pub key:     String,
    /// The line the strip shows: what changes and to what.
    pub label:   String,
    /// The command the confirm button writes.
    pub command: Command
}

impl PendingChange {
    /// The value the change writes, for commands that carry one.
    #[must_use]
    pub fn value(&self) -> Option<&str> {
        match &self.command {
            Command::SetField { value, .. } => Some(value),
            _ => None
        }
    }
}

/// The config key the NPU selection writes.
pub const NPU_KEY: &str = "halogen_npu_models";

static PENDING_CHANGES: Mutex<Vec<PendingChange>> = Mutex::new(Vec::new());

/// Queues one config change for confirmation, replacing whatever the
/// queue already holds for the same key.
pub fn queue_change(change: PendingChange) {
    if let Ok(mut queue) = PENDING_CHANGES.lock() {
        match queue.iter().position(|held| held.key == change.key) {
            Some(at) => queue[at] = change,
            None => queue.push(change)
        }
    }
}

/// Queues the NPU selection: one pending change carrying the joined
/// list, labelled with the list or the off word when it empties.
pub fn queue_npu_selection(prefix: &str, value: String) {
    let locale = crate::strings::locale();
    let label = if value.is_empty() {
        format!("{prefix} → {}", crate::strings::t_in("confirm.off", locale))
    } else {
        format!("{prefix} → {value}")
    };
    queue_change(PendingChange {
        key:     NPU_KEY.to_string(),
        label,
        command: Command::SetField {
            key:   NPU_KEY.to_string(),
            value
        }
    });
}

/// The value the queue already holds for one key, so a queued change
/// builds on the last click instead of the config on disk.
#[must_use]
pub fn pending_value(key: &str) -> Option<String> {
    PENDING_CHANGES
        .lock()
        .ok()
        .and_then(|queue| {
            queue
                .iter()
                .find(|held| held.key == key)
                .and_then(PendingChange::value)
                .map(str::to_string)
        })
}

/// The queued changes, in the order the clicks made them.
#[must_use]
pub fn pending_changes() -> Vec<PendingChange> {
    match PENDING_CHANGES.lock() {
        Ok(queue) => queue.clone(),
        Err(error) => error.into_inner().clone()
    }
}

/// Takes every queued change and empties the queue.
fn take_changes() -> Vec<PendingChange> {
    match PENDING_CHANGES.lock() {
        Ok(mut queue) => std::mem::take(&mut *queue),
        Err(error) => error.into_inner().clone()
    }
}

/// Drops every queued change without writing anything.
pub fn clear_changes() {
    let _ = take_changes();
}

/// Writes every queued change through the control layer on a thread of
/// its own and empties the queue. An empty queue does nothing.
pub fn confirm_changes() {
    let batch: Vec<Command> =
        take_changes().into_iter().map(|change| change.command).collect();
    if batch.is_empty() {
        return;
    }
    thread::spawn(move || {
        for command in batch {
            control::apply(&command);
        }
    });
}

/// The lock the tests that share the pending queue take, one at a time.
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        sync::{
            Arc, PoisonError,
            atomic::{AtomicBool, Ordering},
            MutexGuard
        }
    };

    use super::{
        PendingChange, clear_changes, clear_pending, join_npu, note_pending, panels_forced,
        pending, pending_changes, pending_value, queue_change, run, split_npu, toggle_panels
    };
    use xenon::control::Command;

    fn change(key: &str, value: &str) -> PendingChange {
        PendingChange {
            key:     key.to_string(),
            label:   format!("{key} → {value}"),
            command: Command::SetField {
                key:   key.to_string(),
                value: value.to_string()
            }
        }
    }

    #[test]
    fn the_pending_queue_holds_one_change_per_key_and_clears() {
        let _lock: MutexGuard<'_, ()> =
            super::TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        clear_changes();
        queue_change(change("a", "1"));
        queue_change(change("b", "2"));
        queue_change(change("a", "3"));
        let held = pending_changes();
        assert_eq!(held.len(), 2, "a second change on one key replaces the first");
        assert_eq!(held[0].label, "a → 3");
        assert_eq!(held[0].value(), Some("3"));
        assert_eq!(pending_value("a").as_deref(), Some("3"));
        assert_eq!(pending_value("missing"), None);
        clear_changes();
        assert_eq!(pending_changes().len(), 0);
    }

    #[test]
    fn the_npu_selection_queues_under_its_own_key() {
        let _lock: MutexGuard<'_, ()> =
            super::TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        clear_changes();
        super::queue_npu_selection("NPU", "asr,tts".to_string());
        assert_eq!(pending_value(super::NPU_KEY).as_deref(), Some("asr,tts"));
        clear_changes();
        super::queue_npu_selection("NPU", String::new());
        let held = pending_changes();
        assert_eq!(held.len(), 1);
        assert!(held[0].label.ends_with("→ off") || held[0].label.ends_with("→ выкл"));
        clear_changes();
    }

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
