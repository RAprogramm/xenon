//! Xenon status: the bar item, the panel and the desktop widget that show
//! the server status and the log tail. The data lives in two plain files the
//! `xenon widget` command writes; the plugin reads them through the
//! `files.read` capability, so the person grants the folder once in Studio.

mod files;
mod tree;

use std::cell::RefCell;

wit_bindgen::generate!({ world: "plugin", path: "wit" });

use files::{
    PayloadValue, Status, base64_decode, json_id, json_objects, json_str, json_u64, payload
};
use mandara::plugin::{
    broker, host, storage,
    types::Tone,
    ui::{self, Kind as K, Surface, Value}
};
use tree::Tree;

/// The features this plugin uses (`negotiate`).
const FEATURES: &[&str] = &["ui.layout", "ui.scroll", "broker", "files.read"];

/// The two files `xenon widget` writes into the granted folder.
const STATUS_FILE: &str = "status.env";
const LOG_FILE: &str = "log.txt";

/// How much of the log the widget reads at once.
const LOG_TAIL_BYTES: u64 = 8192;
/// How long the plugin waits before asking again after a problem.
const RETRY_MS: u64 = 60_000;
/// How old the status may get before the footer says so.
const STALE_MS: u64 = 60_000;

/// Spacing and sizes on Mandara's 4 px rhythm.
const SECTION_GAP: f32 = 16.0;
const ROW_GAP: f32 = 8.0;
const TIGHT_GAP: f32 = 4.0;
const TITLE_PX: f32 = 20.0;
const CAPTION_PX: f32 = 11.0;
/// The height of the log scroll in the panel. The panel height is capped by
/// the screen, so the scroll stays modest to leave the footer in sight.
const LOG_SCROLL_PX: f32 = 160.0;
/// The width of the KV meter in a row.
const METER_PX: f32 = 120.0;

/// Where the file pipeline is: one broker request in flight at a time.
#[derive(Clone, Default)]
enum Stage {
    /// Nothing in flight.
    #[default]
    Idle,
    /// Waiting for the granted folders.
    Folders,
    /// Waiting for the entries of one folder; the rest queue up.
    Entries {
        /// The folders left to try.
        queue: Vec<String>
    },
    /// Waiting for the status file; the log file waits for it.
    StatusRead {
        /// The log file's handle, 0 when missing.
        log_handle: u64,
        /// The log file's size.
        log_size:   u64
    },
    /// Waiting for the log tail.
    LogRead
}

/// Which half of the desktop widget is on screen.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Status,
    Log
}

/// Everything the views remember between calls: small, nothing that grows.
#[derive(Default)]
struct State {
    /// The last status document, cached across restarts in storage.
    status:     Option<Status>,
    /// The last log tail.
    log:        String,
    /// The pipeline stage.
    stage:      Stage,
    /// The request the pipeline waits for.
    pending:    Option<u64>,
    /// When the last full fetch finished.
    fetched_ms: u64,
    /// When the pipeline may ask again after a problem.
    retry_at:   u64,
    /// The last problem or hint for the footer.
    note:       String,
    /// The open widget tab.
    tab:        Tab
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// The refresh interval from the `refresh_s` setting, in milliseconds.
fn interval_ms() -> u32 {
    let seconds = host::setting("refresh_s")
        .as_deref()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .unwrap_or(5.0);
    (seconds.clamp(2.0, 60.0) * 1000.0) as u32
}

// ── The file pipeline ────────────────────────────────────────────────────

/// Queues one broker request and records what the pipeline waits for.
fn submit(stage: Stage, capability: &str, operation: &str, body: &str) {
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
fn fail(why: &str) {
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

/// Starts a fetch when the data is missing or old.
fn kick() {
    let now = host::now_unix_ms();
    let due = with(|s| {
        matches!(s.stage, Stage::Idle)
            && now >= s.retry_at
            && match s.status {
                None => true,
                Some(_) => now.saturating_sub(s.fetched_ms) >= u64::from(interval_ms())
            }
    });
    if due {
        submit(Stage::Folders, "files.folders", "folders", "{}");
    }
}

/// One payload field: all digits become a number, anything else stays text.
fn field(value: &str) -> PayloadValue {
    match value.parse::<u64>() {
        Ok(number) => PayloadValue::Number(number),
        Err(_) => PayloadValue::Text(value.to_string())
    }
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
fn choose_folder() -> Result<String, String> {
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
fn handle_reply(body: &str) {
    let stage = with(|s| std::mem::replace(&mut s.stage, Stage::Idle));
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

// ── Views ────────────────────────────────────────────────────────────────

/// The bar item: the decode rate while the server runs, its state otherwise.
fn bar() -> ui::View {
    let status = with(|s| s.status.clone());
    let mut t = Tree::default();

    let (text, tone, hint) = match &status {
        Some(status) if status.running() => {
            let decode = status.number("DECODE_TOK_S");
            (
                if decode > 0.0 {
                    format!("{decode:.0} tok/s")
                } else {
                    "up".to_string()
                },
                Tone::Success,
                format!("Xenon — {}", status.get("MODEL"))
            )
        }
        Some(_) => (
            "down".to_string(),
            Tone::Error,
            "Xenon — the server is not running".to_string()
        ),
        None => (
            "no data".to_string(),
            Tone::Muted,
            "Xenon — waiting for the status files".to_string()
        )
    };

    let label = t.text(&text, 0.0);
    t.tone(label, tone);
    t.node(label).hint = hint;
    let root = t.row(TIGHT_GAP, &[label]);
    t.view(root, "")
}

/// A settings-list row: a muted label, then its value at the trailing edge.
fn line(t: &mut Tree, label: &str, value: &str) -> u32 {
    let label = t.text(label, 0.0);
    t.tone(label, Tone::Muted);
    let spacer = t.add(K::Spacer, "");
    let value = t.text(value, 0.0);
    let row = t.row(ROW_GAP, &[label, spacer, value]);
    t.grow(row);
    row
}

/// The header: the title and the state caption under it.
fn header(t: &mut Tree) -> u32 {
    let status = with(|s| s.status.clone());
    let title = t.text("Xenon", TITLE_PX);
    t.bold(title);

    let (caption, tone) = match &status {
        Some(status) if status.running() => (
            format!("Up · v{} · {}", status.get("VERSION"), status.get("MODEL")),
            Tone::Muted
        ),
        Some(_) => ("Not running".to_string(), Tone::Error),
        None => ("No data yet".to_string(), Tone::Muted)
    };
    let caption = t.text(&caption, CAPTION_PX);
    t.tone(caption, tone);

    let words = t.column(TIGHT_GAP, &[title, caption]);
    t.grow(words);
    t.row(ROW_GAP, &[words])
}

/// The status rows in one group.
fn status_group(t: &mut Tree, status: &Status) -> u32 {
    let sidecars = status.get("NPU");
    let sidecars = if sidecars.is_empty() {
        "0".to_string()
    } else {
        (sidecars.split(',').count()).to_string()
    };

    let generated = grouped(status.get("GENERATED"));

    let rows = vec![
        line(t, "Model", or_dash(status.get("MODEL"))),
        line(t, "Version", or_dash(status.get("VERSION"))),
        line(t, "Chats at once", or_zero(status.get("SLOTS"))),
        line(t, "In flight", or_zero(status.get("IN_FLIGHT"))),
        line(t, "Queued", or_zero(status.get("QUEUED"))),
        line(t, "Decode", &rate(status.get("DECODE_TOK_S"))),
        line(t, "Prompt", &rate(status.get("PROMPT_TOK_S"))),
        line(t, "Generated", or_dash(&generated)),
        line(t, "KV cache", &kv_text(status)),
        meter(t, status),
        line(t, "Search", or_dash(status.get("SEARCH"))),
        line(t, "NPU sidecars", &sidecars),
    ];
    t.group(&rows)
}

/// The KV cache as a meter row under its text row.
fn meter(t: &mut Tree, status: &Status) -> u32 {
    let used = status.number("KV_USED");
    let total = status.number("KV_TOTAL");
    let share = if total > 0.0 {
        (used / total).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };

    let node = t.add(K::Meter, "");
    let n = t.node(node);
    n.value = share;
    n.style.width = METER_PX;
    n.hint = format!(
        "KV cache: {} of {} positions",
        grouped(&used.to_string()),
        grouped(&total.to_string())
    );
    let row = t.row(0.0, &[node]);
    t.grow(row);
    row
}

/// An empty value reads as a dash.
fn or_dash(value: &str) -> &str {
    if value.is_empty() { "—" } else { value }
}

/// "0" for an empty count.
fn or_zero(value: &str) -> &str {
    if value.is_empty() { "0" } else { value }
}

/// A rate with its unit.
fn rate(value: &str) -> String {
    if value.is_empty() {
        "—".to_string()
    } else {
        format!("{value} tok/s")
    }
}

/// Digits with thousands separators.
fn grouped(value: &str) -> String {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (index, letter) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            out.push(',');
        }
        out.push(letter);
    }
    out.chars().rev().collect()
}

/// The KV cache text: the share and the positions.
fn kv_text(status: &Status) -> String {
    let used = status.number("KV_USED");
    let total = status.number("KV_TOTAL");
    if total <= 0.0 {
        return "—".to_string();
    }
    format!(
        "{:.0}% · {} / {}",
        used / total * 100.0,
        grouped(&used.to_string()),
        grouped(&total.to_string())
    )
}

/// The log tail: a caption and the last lines in a scroll.
fn log_section(t: &mut Tree) -> u32 {
    let log = with(|s| s.log.clone());
    let caption = t.text("Log", CAPTION_PX);
    t.bold(caption);
    t.tone(caption, Tone::Muted);

    let mut nodes = Vec::new();
    let lines: Vec<&str> = log.lines().rev().take(60).collect();
    if lines.is_empty() {
        let hint = t.text("No log yet", CAPTION_PX);
        t.tone(hint, Tone::Muted);
        nodes.push(hint);
    } else {
        for text in lines.iter().rev() {
            let node = t.text(text, CAPTION_PX);
            t.tone(node, Tone::Muted);
            nodes.push(node);
        }
    }

    let column = t.column(TIGHT_GAP, &nodes);
    let scroll = t.add(K::Scroll, "");
    t.node(scroll).style.height = LOG_SCROLL_PX;
    t.children(scroll, &[column]);
    let body = t.group(&[scroll]);

    t.column(ROW_GAP, &[caption, body])
}

/// "Updated … ago", or a warning when the data stopped coming.
fn footer(t: &mut Tree) -> u32 {
    let (note, age, have_status) = with(|s| {
        let age = match &s.status {
            Some(status) => host::now_unix_ms().saturating_sub(status.updated_ms()),
            None => 0
        };
        (s.note.clone(), age, s.status.is_some())
    });

    let had_note = !note.is_empty();
    let summary = if had_note {
        note
    } else if age > STALE_MS {
        format!(
            "Updated {} ago — the xenon widget timer may be off",
            ago(age)
        )
    } else {
        format!("Updated {} ago", ago(age))
    };
    let mut kids = Vec::new();
    let text = t.text(&summary, CAPTION_PX);
    let warning = had_note || age > STALE_MS;
    t.tone(text, if warning { Tone::Warning } else { Tone::Muted });
    kids.push(text);

    if !have_status {
        let hint = t.text(
            "Pick the folder ~/.local/state/xenon/widget in the chooser.",
            CAPTION_PX
        );
        t.tone(hint, Tone::Muted);
        kids.push(hint);
        let button = t.add(K::Button, "Choose folder…");
        let n = t.node(button);
        n.id = "choose".into();
        n.action = "choose".into();
        n.style.tone = Tone::Muted;
        kids.push(button);
    }

    t.column(TIGHT_GAP, &kids)
}

/// The seconds or minutes an age reads as.
fn ago(ms: u64) -> String {
    if ms < 60_000 {
        format!("{} s", ms / 1000)
    } else if ms < 3_600_000 {
        format!("{} min", ms / 60_000)
    } else {
        format!("{} h", ms / 3_600_000)
    }
}

/// The panel: the header, the status group, the log and the footer.
fn panel() -> ui::View {
    let mut t = Tree::default();
    let mut rows = vec![header(&mut t)];
    if let Some(status) = with(|s| s.status.clone()) {
        rows.push(status_group(&mut t, &status));
    }
    rows.push(log_section(&mut t));
    rows.push(footer(&mut t));
    let root = t.column(SECTION_GAP, &rows);
    t.view(root, "")
}
/// The desktop widget: tabs for status and log, then the active half.
fn desktop(context: &ui::Context) -> ui::View {
    let status = with(|s| s.status.clone());
    let log = with(|s| s.log.clone());
    let tab = with(|s| s.tab);
    let mut t = Tree::default();

    let tab_buttons = tab_buttons(&mut t, tab);
    let body = match tab {
        Tab::Status => status_body(&mut t, &status),
        Tab::Log => log_body(&mut t, &log, context.height)
    };

    let root = match tab_buttons {
        Some(buttons) => t.column(TIGHT_GAP, &[buttons, body]),
        None => body
    };
    t.view(root, "")
}

/// The two tab buttons: Status and Log. The active one is accent-toned.
fn tab_buttons(t: &mut Tree, tab: Tab) -> Option<u32> {
    let status_button = t.add(K::Button, "Status");
    let n = t.node(status_button);
    n.id = "tab-status".into();
    n.action = "tab-status".into();
    n.style.tone = if tab == Tab::Status {
        Tone::Accent
    } else {
        Tone::Muted
    };

    let log_button = t.add(K::Button, "Log");
    let n = t.node(log_button);
    n.id = "tab-log".into();
    n.action = "tab-log".into();
    n.style.tone = if tab == Tab::Log {
        Tone::Accent
    } else {
        Tone::Muted
    };

    Some(t.row(TIGHT_GAP, &[status_button, log_button]))
}

/// The status half of the widget.
fn status_body(t: &mut Tree, status: &Option<Status>) -> u32 {
    let mut rows = Vec::new();

    let (state, tone) = match status {
        Some(status) if status.running() => ("Up", Tone::Success),
        Some(_) => ("Down", Tone::Error),
        None => ("No data", Tone::Muted)
    };
    let title = t.text(&format!("● {state}"), 14.0);
    t.bold(title);
    t.tone(title, tone);
    rows.push(title);

    if let Some(status) = status {
        let model = t.text(
            &format!(
                "{} · v{}",
                or_dash(status.get("MODEL")),
                or_dash(status.get("VERSION"))
            ),
            CAPTION_PX
        );
        t.tone(model, Tone::Muted);
        rows.push(model);

        let numbers = t.text(
            &format!(
                "{} tok/s · {} chats · KV {}",
                status.number("DECODE_TOK_S"),
                status.get("IN_FLIGHT"),
                kv_share(status)
            ),
            CAPTION_PX
        );
        rows.push(numbers);

        let age = host::now_unix_ms().saturating_sub(status.updated_ms());
        let updated = t.text(&format!("Updated {} ago", ago(age)), CAPTION_PX);
        t.tone(updated, Tone::Muted);
        rows.push(updated);
    }

    t.column(TIGHT_GAP, &rows)
}

/// The log half of the widget: server start events first, then the rest,
/// each line coloured by its level.
fn log_body(t: &mut Tree, log: &str, height: f32) -> u32 {
    let lines: Vec<&str> = log.lines().collect::<Vec<_>>();
    if lines.is_empty() {
        let hint = t.text("No log yet", CAPTION_PX);
        t.tone(hint, Tone::Muted);
        return t.column(TIGHT_GAP, &[hint]);
    }

    let mut start_rows = Vec::new();
    let mut rest_rows = Vec::new();

    let show = if height >= 220.0 { 6 } else { 3 };
    let tail: Vec<&str> = lines.iter().rev().take(show).copied().collect();

    for text in tail.iter().rev() {
        let entry = level_prefix(text);
        let node = t.text(&entry.text, CAPTION_PX);
        t.tone(node, entry.tone);
        if entry.is_start {
            start_rows.push(node);
        } else {
            rest_rows.push(node);
        }
    }

    let mut rows = Vec::new();
    if !start_rows.is_empty() {
        let head = t.text("Server start", CAPTION_PX);
        t.bold(head);
        t.tone(head, Tone::Muted);
        rows.push(head);
        rows.extend(start_rows);
    }
    if !rest_rows.is_empty() {
        let head = t.text("Log", CAPTION_PX);
        t.bold(head);
        t.tone(head, Tone::Muted);
        rows.push(head);
        rows.extend(rest_rows);
    }

    t.column(TIGHT_GAP, &rows)
}

/// One log line with its level prefix and Mandara tone.
struct LogEntry {
    /// The text with a one-character level prefix.
    text:     String,
    /// The Mandara tone for the line.
    tone:     Tone,
    /// Whether the line belongs to the server-start block.
    is_start: bool
}

/// Split a widget log line into its prefix, tone and block.
fn level_prefix(line: &str) -> LogEntry {
    let (prefix, rest) = line.split_at(2.min(line.len()));
    let (tone, is_start) = match prefix {
        "\u{2716} " => (Tone::Error, false),
        "\u{25b2} " => (Tone::Warning, false),
        "\u{25cf} " => (Tone::Success, true),
        "\u{2022} " => (Tone::Muted, false),
        _ => (Tone::Muted, false)
    };
    LogEntry {
        text: rest.to_string(),
        tone,
        is_start
    }
}

/// The KV share as a percent.
fn kv_share(status: &Status) -> String {
    let used = status.number("KV_USED");
    let total = status.number("KV_TOTAL");
    if total <= 0.0 {
        return "—".to_string();
    }
    format!("{:.0}%", used / total * 100.0)
}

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
        Ok(())
    }

    fn refresh_ms() -> u32 {
        interval_ms()
    }

    fn render(_theme: Palette, context: ui::Context) -> Option<ui::View> {
        kick();
        match context.surface {
            Surface::Bar => Some(bar()),
            Surface::Panel => Some(panel()),
            Surface::Desktop if context.outlet == "status" => Some(desktop(&context)),
            _ => None
        }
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
            ("tab-status", Value::Activate) => {
                with(|s| s.tab = Tab::Status);
            }
            ("tab-log", Value::Activate) => {
                with(|s| s.tab = Tab::Log);
            }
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
