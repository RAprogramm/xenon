// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The file pipeline: one broker request in flight at a time, from the
//! granted folders to the status document and the log tail.

use std::mem::replace;

use crate::{
    files::{
        PayloadValue, Status, base64_decode, json_id, json_objects, json_str, json_u64, payload
    },
    mandara::plugin::{broker, host, storage},
    state::{Stage, interval_ms, with}
};

/// The two files `xenon widget` writes into the granted folder.
const STATUS_FILE: &str = "status.env";
const LOG_FILE: &str = "log.txt";

/// How much of the log the widget reads at once.
const LOG_TAIL_BYTES: u64 = 8192;
/// How long the plugin waits before asking again after a problem.
const RETRY_MS: u64 = 60_000;

/// Queues one broker request and records what the pipeline waits for.
pub fn submit(stage: Stage, capability: &str, operation: &str, body: &str) {
    let request = broker::Request {
        capability: capability.to_string(),
        operation:  operation.to_string(),
        payload:    body.to_string()
    };
    match broker::submit(&request) {
        Ok(id) => with(|s| {
            s.stage = stage;
            s.pending = Some(id);
            s.note.clear();
        }),
        Err(why) => fail(&why)
    }
}

/// What the footer says when a request was refused.
pub fn fail(why: &str) {
    let note = if why.contains("grant") {
        format!("Allow the files for this plugin in Studio → Plugins → Xenon status ({why})")
    } else {
        why.to_string()
    };
    with(|s| {
        s.stage = Stage::Idle;
        s.pending = None;
        s.retry_at = host::now_unix_ms() + RETRY_MS;
        s.note = note;
    });
}

/// Drops the freshness counters and starts a fetch right away: the Retry
/// and Refresh buttons call this, and the auto timer keeps its own pace.
pub fn refresh_now() {
    with(|s| {
        s.fetched_ms = 0;
        s.retry_at = 0;
    });
    kick();
}

/// Starts a fetch when the data is missing or old.
pub fn kick() {
    let now = host::now_unix_ms();
    let due = with(|s| {
        matches!(s.stage, Stage::Idle)
            && now >= s.retry_at
            && (s.status.is_none() || now.saturating_sub(s.fetched_ms) >= u64::from(interval_ms()))
    });
    if due {
        submit(Stage::Folders, "files.folders", "folders", "{}");
    }
}

/// One payload field: all digits become a number, anything else stays text.
fn field(value: &str) -> PayloadValue {
    value.parse::<u64>().map_or_else(
        |_| PayloadValue::Text(value.to_string()),
        PayloadValue::Number
    )
}

/// The folders arrived: try the first one.
fn on_folders(body: &str) {
    let ids: Vec<String> = json_objects(body)
        .iter()
        .filter_map(|object| json_id(object, "id"))
        .collect();
    if ids.is_empty() {
        with(|s| {
            s.stage = Stage::Idle;
            s.pending = None;
            s.retry_at = host::now_unix_ms() + RETRY_MS;
            s.note = format!(
                "Grant the xenon widget folder in Studio → Plugins → Xenon status (the folder holds {STATUS_FILE})."
            );
        });
        return;
    }
    ask_entries(ids);
}

/// Asks one folder for its entries.
fn ask_entries(queue: Vec<String>) {
    let mut queue = queue;
    let Some(folder) = queue.first().cloned() else {
        return;
    };
    let body = payload(&[
        ("folder", field(&folder)),
        ("offset", PayloadValue::Number(0)),
        ("limit", PayloadValue::Number(60))
    ]);
    queue.remove(0);
    submit(
        Stage::Entries {
            queue
        },
        "files.read",
        "entries",
        &body
    );
}

/// The entries arrived: find the two files, or try the next folder.
fn on_entries(body: &str, queue: Vec<String>) {
    let mut status_file = None;
    let mut log_file = None;
    for object in json_objects(body) {
        let name = json_str(&object, "name").unwrap_or_default();
        let Some(handle) = json_u64(&object, "handle") else {
            continue;
        };
        let size = json_u64(&object, "size").unwrap_or(0);
        if name == STATUS_FILE {
            status_file = Some(handle);
        } else if name == LOG_FILE {
            log_file = Some((handle, size));
        }
    }
    match status_file {
        Some(handle) => {
            let (log_handle, log_size) = log_file.unwrap_or((0, 0));
            let body = payload(&[
                ("file", PayloadValue::Number(handle)),
                ("offset", PayloadValue::Number(0)),
                ("limit", PayloadValue::Number(65536))
            ]);
            submit(
                Stage::StatusRead {
                    log_handle,
                    log_size
                },
                "files.read",
                "read",
                &body
            );
        }
        None => {
            if queue.is_empty() {
                with(|s| {
                    s.stage = Stage::Idle;
                    s.pending = None;
                    s.retry_at = host::now_unix_ms() + RETRY_MS;
                    s.note = format!(
                        "No {STATUS_FILE} in the granted folder — pick the xenon widget folder in Studio."
                    );
                });
            } else {
                ask_entries(queue);
            }
        }
    }
}

/// The status file arrived: keep it, then ask for the log tail.
fn on_status_read(body: &str, log_handle: u64, log_size: u64) {
    match decoded(body) {
        Some(text) => {
            let status = Status::parse(&text);
            let _ = storage::set("status", &text);
            with(|s| s.status = Some(status));
            if log_handle > 0 {
                let offset = log_size.saturating_sub(LOG_TAIL_BYTES);
                let body = payload(&[
                    ("file", PayloadValue::Number(log_handle)),
                    ("offset", PayloadValue::Number(offset)),
                    ("limit", PayloadValue::Number(LOG_TAIL_BYTES))
                ]);
                submit(Stage::LogRead, "files.read", "read", &body);
            } else {
                finish();
            }
        }
        None => fail("The status file could not be decoded")
    }
}

/// The log tail arrived: keep it and close the fetch.
fn on_log_read(body: &str) {
    if let Some(text) = decoded(body) {
        let _ = storage::set("log", &text);
        with(|s| s.log = text);
    }
    finish();
}

/// Closes a fetch: the pipeline is idle and the data counts as fresh.
fn finish() {
    with(|s| {
        s.stage = Stage::Idle;
        s.pending = None;
        s.fetched_ms = host::now_unix_ms();
        s.note.clear();
    });
}

/// The body of a `read` reply as text.
fn decoded(body: &str) -> Option<String> {
    let body = json_str(body, "body")?;
    let bytes = base64_decode(&body)?;
    Some(String::from_utf8_lossy(&bytes).to_string())
}

/// Opens the folder chooser where the widget folder gets granted.
pub fn choose_folder() -> Result<String, String> {
    let request = broker::Request {
        capability: "files.folders".to_string(),
        operation:  "choose".to_string(),
        payload:    "{}".to_string()
    };
    match broker::submit(&request) {
        Ok(_) => {
            host::log("choose: the folder chooser was requested");
            with(|s| {
                s.note = "Pick the xenon widget folder in the chooser.".to_string();
            });
            Ok("The folder chooser is open. Pick ~/.local/state/xenon/widget.".to_string())
        }
        Err(why) => {
            host::log(&format!("choose: the chooser was refused: {why}"));
            with(|s| {
                s.note = format!("The chooser was refused: {why}");
            });
            Err(why)
        }
    }
}

/// Routes one broker reply through the pipeline.
pub fn handle_reply(body: &str) {
    let stage = with(|s| replace(&mut s.stage, Stage::Idle));
    match stage {
        Stage::Folders => on_folders(body),
        Stage::Entries {
            queue
        } => on_entries(body, queue),
        Stage::StatusRead {
            log_handle,
            log_size
        } => on_status_read(body, log_handle, log_size),
        Stage::LogRead => on_log_read(body),
        Stage::Idle => {}
    }
}
