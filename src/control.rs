// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The control layer: one command vocabulary, the serialized executor that
//! applies it, and the queue that carries commands between processes.
//!
//! The voice agent translates what it hears into a [`Command`] and hands it
//! to [`apply_report`]; the executor holds one command at a time, so the
//! commands of one process never interleave container work. [`enqueue_to`]
//! and [`drain`] move the same vocabulary between processes under a file
//! lock: appends and drains serialize against each other, so a drain never
//! loses a concurrent append.

use std::{
    env::var_os,
    fs,
    io::{self, Read, Write},
    os::unix::io::AsRawFd,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering}
    }
};

use crate::{
    config::{self, loader::rewrite_config_key},
    server::{
        stop::stop_all_model_containers,
        use_cmd::{UseOptions, use_model}
    }
};

/// One intent, as a click, an MCP call, or a CLI argument carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Serve the model under this key; none serves the model served last.
    Serve(Option<String>),
    /// Stop every model container.
    Stop,
    /// Serve the model the server served last.
    Restart,
    /// Write one config key with one value.
    SetField { key: String, value: String },
    /// Move the window to this view target.
    Navigate(String)
}

impl Command {
    /// The wire form the control queue stores: one line, no separators.
    #[must_use]
    pub fn wire(&self) -> String {
        match self {
            Self::Serve(model) => model
                .clone()
                .map_or_else(|| "serve:".to_string(), |model| format!("serve:{model}")),
            Self::Stop => "stop".to_string(),
            Self::Restart => "restart".to_string(),
            Self::SetField {
                key,
                value
            } => format!("set:{key}={value}"),
            Self::Navigate(target) => format!("nav:{target}")
        }
    }
}

/// Reads one command from its wire form, trimming surrounding space.
#[must_use]
pub fn parse(text: &str) -> Option<Command> {
    let text = text.trim();
    if text == "stop" {
        return Some(Command::Stop);
    }
    if text == "restart" {
        return Some(Command::Restart);
    }
    if let Some(model) = text.strip_prefix("serve:") {
        return Some(Command::Serve(if model.is_empty() {
            None
        } else {
            Some(model.to_string())
        }));
    }
    if let Some(rest) = text.strip_prefix("set:") {
        let (key, value) = rest.split_once('=')?;
        if key.is_empty() {
            return None;
        }
        return Some(Command::SetField {
            key:   key.to_string(),
            value: value.to_string()
        });
    }
    if let Some(target) = text.strip_prefix("nav:") {
        if target.is_empty() {
            return None;
        }
        return Some(Command::Navigate(target.to_string()));
    }
    None
}

/// The control queue path under the runtime directory.
#[must_use]
pub fn queue_path() -> Option<PathBuf> {
    var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("xenon-control.jsonl"))
}

/// Takes the exclusive advisory lock that makes the queue atomic: it
/// serializes appends against the read-and-clear of a drain. The lock
/// releases when the file closes, so there is no explicit unlock.
///
/// The `flock` call itself is safe: the descriptor belongs to the open file
/// and stays valid for the call, and the kernel drops the lock when the
/// file closes.
///
/// # Notes
///
/// - SAFETY: the descriptor belongs to the open file and stays valid for the
///   call; the kernel drops the lock when the file closes.
fn lock(file: &fs::File) -> io::Result<()> {
    let status = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Appends one command to the queue at `path`. A wire form carrying a line
/// break is refused: the queue is line based and such a line would corrupt it.
///
/// # Errors
///
/// Returns an error when the queue file cannot be opened, locked, or written.
pub fn enqueue_to(path: &Path, command: &Command) -> io::Result<()> {
    let wire = command.wire();
    if wire.is_empty() || wire.contains(['\n', '\r']) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the command wire form carries a line break"
        ));
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    lock(&file)?;
    writeln!(file, "{wire}")
}

/// Reads every queued command at `path` and clears the file. Unreadable lines
/// are skipped; a missing queue reads as empty.
///
/// # Errors
///
/// Returns an error when the queue file cannot be read or truncated.
pub fn drain_from(path: &Path) -> io::Result<Vec<Command>> {
    let Ok(mut file) = fs::OpenOptions::new().read(true).write(true).open(path) else {
        return Ok(vec![]);
    };
    lock(&file)?;
    let mut content = String::new();
    file.read_to_string(&mut content)?;
    let commands: Vec<Command> = content.lines().filter_map(parse).collect();
    if !commands.is_empty() {
        file.set_len(0)?;
    }
    Ok(commands)
}

/// Drains the runtime control queue, empty when there is none.
#[must_use]
pub fn drain() -> Vec<Command> {
    queue_path()
        .and_then(|path| drain_from(&path).ok())
        .unwrap_or_default()
}

static APPLY_LOCK: Mutex<()> = Mutex::new(());

static BUSY: AtomicBool = AtomicBool::new(false);

static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Resets the busy flag however the executor call ends: a panic inside the
/// operation must not leave the executor marked busy for the life of the
/// process.
struct BusyGuard;

impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

/// Whether an executor command runs right now.
#[must_use]
pub fn busy() -> bool {
    BUSY.load(Ordering::Acquire)
}

/// The error the last executor command reported.
#[must_use]
pub fn last_error() -> Option<String> {
    LAST_ERROR.lock().ok().and_then(|error| error.clone())
}

/// Runs one command through the serialized executor with `op`, marking the
/// executor busy for the duration and remembering the outcome as the last
/// error.
///
/// # Errors
///
/// Returns whatever `op` returns.
pub fn run_serialized(
    command: &Command,
    op: impl Fn(&Command) -> Result<(), String>
) -> Result<(), String> {
    let _guard = APPLY_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let _busy = BusyGuard;
    BUSY.store(true, Ordering::Release);
    let result = op(command);
    *LAST_ERROR.lock().unwrap_or_else(PoisonError::into_inner) = result.as_ref().err().cloned();
    result
}

/// Serves one model on a runtime of the calling thread's own.
fn serve_model(model: Option<String>) -> Result<(), String> {
    let config = config::load_machine_settings().unwrap_or_default();
    let options = UseOptions {
        model,
        ..UseOptions::default()
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime
        .block_on(use_model(&config, options))
        .map_err(|error| error.to_string())
}

/// The domain operation one command stands for. Navigation stands for
/// nothing here: the window reads it from the queue and moves itself.
fn domain(command: &Command) -> Result<(), String> {
    match command {
        Command::Serve(model) => serve_model(model.clone()),
        Command::Restart => serve_model(None),
        Command::Stop => stop_all_model_containers().map_err(|error| error.to_string()),
        Command::SetField {
            key,
            value
        } => rewrite_config_key(&config::source_path(), key, value)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Command::Navigate(_) => Ok(())
    }
}

/// Applies one command and reports the executor's verdict.
///
/// The caller speaks the outcome, so a failed action must never read as a
/// success: the `Err` carries the executor's own words.
///
/// # Errors
///
/// Returns the executor's own failure text when the command did not
/// complete; the machine keeps whatever state it reached.
pub fn apply_report(command: &Command) -> Result<(), String> {
    run_serialized(command, domain)
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        panic::{AssertUnwindSafe, catch_unwind},
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering}
        },
        thread,
        time::Duration
    };

    use super::{Command, busy, drain_from, enqueue_to, last_error, parse, run_serialized};

    /// The guard that keeps the executor tests from reading each other.
    ///
    /// `busy()` and `last_error()` read state the whole process shares, and
    /// `run_serialized` serializes the commands but not the reading of that
    /// state: a command of another test is still busy while this one checks
    /// the flag. The tests that assert on it take this guard first.
    static EXECUTOR_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Take the guard the executor tests hold while they run.
    fn executor_test() -> std::sync::MutexGuard<'static, ()> {
        EXECUTOR_TESTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn the_grammar_reads_every_command_form() {
        assert_eq!(parse("stop"), Some(Command::Stop));
        assert_eq!(parse("restart"), Some(Command::Restart));
        assert_eq!(
            parse("serve:qwen3.5-2b"),
            Some(Command::Serve(Some("qwen3.5-2b".to_string())))
        );
        assert_eq!(parse("serve:"), Some(Command::Serve(None)));
        assert_eq!(
            parse("set:halogen_cache_lead=true"),
            Some(Command::SetField {
                key:   "halogen_cache_lead".to_string(),
                value: "true".to_string()
            })
        );
        assert_eq!(
            parse("nav:full"),
            Some(Command::Navigate("full".to_string()))
        );
        assert_eq!(parse("  stop  "), Some(Command::Stop));
        assert_eq!(parse("garbage"), None);
        assert_eq!(parse("set:onlykey"), None);
    }

    #[test]
    fn every_command_round_trips_through_its_wire_form() {
        let commands = [
            Command::Stop,
            Command::Restart,
            Command::Serve(None),
            Command::Serve(Some("m".to_string())),
            Command::SetField {
                key:   "k".to_string(),
                value: "v".to_string()
            },
            Command::Navigate("full".to_string())
        ];
        for command in commands {
            assert_eq!(parse(&command.wire()), Some(command));
        }
    }

    #[test]
    fn the_queue_round_trips_in_order_and_clears() {
        let dir = tempfile::TempDir::new().expect("a directory of its own");
        let path = dir.path().join("queue.jsonl");
        assert!(fs::write(&path, "garbage\n").is_ok());
        let commands = [
            Command::Stop,
            Command::Serve(Some("m".to_string())),
            Command::SetField {
                key:   "k".to_string(),
                value: "v".to_string()
            }
        ];
        for command in &commands {
            assert!(enqueue_to(&path, command).is_ok());
        }
        let queued = drain_from(&path).expect("the queue reads");
        assert_eq!(queued, commands);
        let empty = drain_from(&path).expect("the queue clears");
        assert_eq!(empty, Vec::new());
        let broken = Command::Serve(Some("two\nlines".to_string()));
        assert!(enqueue_to(&path, &broken).is_err());
    }

    #[test]
    fn the_queue_loses_nothing_under_concurrent_enqueue_and_drain() {
        const ROUNDS: usize = 6;
        const PER_ROUND: usize = 500;
        let dir = tempfile::TempDir::new().expect("a directory of its own");
        let path = dir.path().join("queue.jsonl");
        let drained = Arc::new(AtomicUsize::new(0));
        let producer_done = Arc::new(AtomicBool::new(false));
        let producer = {
            let path = path.clone();
            let producer_done = Arc::clone(&producer_done);
            thread::spawn(move || {
                for round in 0..ROUNDS {
                    for index in 0..PER_ROUND {
                        let command = Command::Navigate(format!("nav-target-{round}-{index}"));
                        enqueue_to(&path, &command).expect("the enqueue lands");
                    }
                }
                producer_done.store(true, Ordering::SeqCst);
            })
        };
        while !producer_done.load(Ordering::SeqCst) {
            let batch = drain_from(&path).expect("the drain reads");
            drained.fetch_add(batch.len(), Ordering::SeqCst);
        }
        producer.join().expect("the producer thread joins");
        let tail = drain_from(&path).expect("the final drain reads");
        drained.fetch_add(tail.len(), Ordering::SeqCst);
        assert_eq!(drained.load(Ordering::SeqCst), ROUNDS * PER_ROUND);
    }

    #[test]
    fn the_executor_never_overlaps_two_commands() {
        let _serial = executor_test();
        let inside = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let inside = Arc::clone(&inside);
                let peak = Arc::clone(&peak);
                thread::spawn(move || {
                    let _: Result<(), String> = run_serialized(&Command::Stop, |_| {
                        let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        thread::sleep(Duration::from_millis(20));
                        inside.fetch_sub(1, Ordering::SeqCst);
                        Ok(())
                    });
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("the executor thread joins");
        }
        assert_eq!(peak.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_executor_marks_busy_and_remembers_the_last_error() {
        let _serial = executor_test();
        let running: Result<(), String> = run_serialized(&Command::Stop, |_| {
            assert!(busy(), "the executor reports busy while the command runs");
            Ok(())
        });
        assert!(running.is_ok());
        assert!(!busy());
        let ok: Result<(), String> = run_serialized(&Command::Stop, |_| Ok(()));
        assert!(ok.is_ok());
        assert_eq!(last_error(), None);
        let failed: Result<(), String> =
            run_serialized(&Command::Stop, |_| Err("boom".to_string()));
        assert!(failed.is_err());
        assert_eq!(last_error(), Some("boom".to_string()));
    }

    #[test]
    fn a_panicking_operation_releases_the_busy_flag() {
        let _serial = executor_test();
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let _: Result<(), String> =
                run_serialized(&Command::Stop, |_| panic!("the operation fails"));
        }));
        assert!(panicked.is_err(), "the panic reaches the caller");
        assert!(!busy(), "the executor is not marked busy after the panic");
    }
}
