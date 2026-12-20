// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The action worker: every click in the window becomes one action that
//! runs on a thread of its own, away from the render loop.

use std::{
    collections::HashSet,
    hash::BuildHasher,
    sync::{
        LazyLock, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering}
    },
    thread
};

use xenon::{
    config::{self, loader::rewrite_config_key},
    server::{
        stop::stop_all_model_containers,
        use_cmd::{UseOptions, use_model}
    }
};

/// One user intent, as a click carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Serve the model under this key, switching away from the current
    /// one; none serves the default model.
    Switch(Option<String>),
    /// Write one config key with one value.
    SetField { key: String, value: String },
    /// Stop every model container.
    Stop,
    /// Serve the model the server served last, or the default one.
    Restart
}

/// The model a switch is heading for, held while the switch runs so the
/// panel can ring the card it is about to serve.
static BUSY_TARGET: Mutex<Option<String>> = Mutex::new(None);

/// Whether a long-running action runs right now.
#[must_use]
pub fn busy() -> bool {
    BUSY.load(Ordering::Acquire)
}

/// The model the running switch heads for, while it runs.
#[must_use]
pub fn busy_target() -> Option<String> {
    BUSY_TARGET.lock().ok().and_then(|target| target.clone())
}

/// The updates the user pressed «update» on, so the panel can show them
/// as taken care of the way the mockup marks them.
static UPDATES_DONE: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

/// Whether the user pressed the update button on this row.
#[must_use]
pub fn update_done(id: &str) -> bool {
    UPDATES_DONE.lock().is_ok_and(|done| done.contains(id))
}

/// Mark one update row as taken care of.
pub fn mark_update_done(id: &str) {
    if let Ok(mut done) = UPDATES_DONE.lock() {
        done.insert(id.to_string());
    }
}

static BUSY: AtomicBool = AtomicBool::new(false);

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

/// The NPU model list as one comma-separated config value, names sorted
/// so the written line never reshuffles between two clicks.
#[must_use]
pub fn join_npu<S: BuildHasher>(names: &HashSet<String, S>) -> String {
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

/// Write one config key on the settings file.
fn write_field(key: &str, value: &str) {
    let path = config::source_path();
    let _ = rewrite_config_key(&path, key, value);
}

/// Serve one model, or the default one when the key is none, on a
/// runtime of the worker thread's own.
fn serve(model: Option<String>) {
    BUSY.store(true, Ordering::Release);
    BUSY_TARGET
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone_from(&model);
    let config = config::load_machine_settings().unwrap_or_default();
    let options = UseOptions {
        model,
        ..UseOptions::default()
    };
    let served = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map(|runtime| runtime.block_on(use_model(&config, options)));
    let _ = served;
    *BUSY_TARGET.lock().unwrap_or_else(PoisonError::into_inner) = None;
    BUSY.store(false, Ordering::Release);
}

/// Run one action on a worker thread of its own, away from the render
/// loop and from the poll thread.
pub fn run(action: Action) {
    thread::spawn(move || match action {
        Action::Switch(model) => serve(model),
        Action::SetField {
            key,
            value
        } => write_field(&key, &value),
        Action::Stop => {
            let _ = stop_all_model_containers();
        }
        Action::Restart => serve(None)
    });
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{join_npu, panels_forced, split_npu, toggle_panels};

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
}
