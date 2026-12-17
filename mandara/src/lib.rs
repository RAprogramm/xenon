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
const FEATURES: &[&str] = &["ui.layout", "ui.choice", "ui.grid", "broker", "files.read"];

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
/// The hero number of the widget, readable from across the room.
const HERO_PX: f32 = 28.0;
/// The value size of a tile and of the hero's unit.
const VALUE_PX: f32 = 16.0;
const TITLE_PX: f32 = 20.0;
const CAPTION_PX: f32 = 13.0;
/// The icon of one status row, in px.
const ICON_PX: f32 = 16.0;
/// The indent of a nested row: the icon width plus the gap, so a nested
/// icon sits under the label of the row above it.
const INDENT_PX: f32 = ICON_PX + ROW_GAP;
/// The sidecar names: one step smaller than the captions, so the longest
/// name stays on one line in a two-column grid.
const SIDECAR_PX: f32 = 12.0;
/// The header icon, beside the title, in px.
const HEADER_ICON_PX: f32 = 22.0;
/// The icon of one widget tile, in px.
const TILE_ICON_PX: f32 = 14.0;
/// The widest the KV meter of the widget gets.
const METER_MAX_PX: f32 = 300.0;
/// The log lines the widget shows while the host sizes it by content.
const LOG_LINES_SIZED: usize = 6;
/// The most log lines the widget shows at any height.
const LOG_LINES_MAX: usize = 20;
/// The chrome above the log lines of the widget, in px.
const LOG_CHROME_PX: f32 = 120.0;
/// The height one log line of the widget takes, in px.
const LOG_ENTRY_PX: f32 = 21.0;
/// The characters that fit one log line of the widget.
const WIDGET_LOG_CHARS: usize = 44;
/// The height of the panel in logical px, as declared in plugin.toml.
const PANEL_HEIGHT_PX: f32 = 740.0;
/// The panel chrome around the log lines, in px: header, tabs, footer,
/// padding and the plugin line the host draws.
const LOG_PANEL_CHROME_PX: f32 = 224.0;
/// The height one wrapped log line of the panel takes, in px.
const LOG_PANEL_LINE_PX: f32 = 21.0;
/// The most characters one log line of the panel may keep.
const LOG_PANEL_CHARS: usize = 50;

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
    Model,
    Log
}

/// The tab a choice value names.
fn tab_of(value: &str) -> Tab {
    match value {
        "log" => Tab::Log,
        "model" => Tab::Model,
        _ => Tab::Status
    }
}

/// The choice value of a tab.
fn tab_name(tab: Tab) -> &'static str {
    match tab {
        Tab::Status => "status",
        Tab::Model => "model",
        Tab::Log => "log"
    }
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
    /// The open desktop widget tab.
    tab:        Tab,
    /// The open panel tab.
    panel_tab:  Tab,
    /// Whether the NPU sidecar list is expanded.
    npu_open:   bool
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

/// The bar item: the lifetime decode average while the server runs, its
/// state otherwise.
fn bar(s: &State) -> ui::View {
    let mut t = Tree::default();

    let (text, tone, hint) = match &s.status {
        Some(status) if status.running() => {
            let text = running_label(status);
            let hint = if active(status) {
                format!("Xenon — {}", activity_caption(status))
            } else {
                format!("Xenon — {}", status.get("MODEL"))
            };
            (text, Tone::Success, hint)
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

/// The bar label while the server runs: the lifetime decode average once it
/// has served, the activity word while it serves nothing yet, and `idle`
/// while it waits.
fn running_label(status: &Status) -> String {
    if !active(status) {
        return "idle".to_string();
    }
    let decode = status.number("DECODE_AVG_TOK_S");
    if decode > 0.0 {
        format!("{decode:.0} tok/s")
    } else {
        "working".to_string()
    }
}

/// A settings-list row: an icon, a muted label, then its value at the
/// trailing edge.
fn line(t: &mut Tree, icon: &str, label: &str, value: &str) -> u32 {
    let glyph = t.icon(icon, ICON_PX);
    t.tone(glyph, Tone::Muted);
    let label = t.text(label, 0.0);
    t.tone(label, Tone::Muted);
    let spacer = t.add(K::Spacer, "");
    let value = t.text(value, 0.0);
    let row = t.row(ROW_GAP, &[glyph, label, spacer, value]);
    t.grow(row);
    row
}

/// The header: the title and the current activity status under it.
fn header(t: &mut Tree, s: &State) -> u32 {
    let title = t.text("Xenon", TITLE_PX);
    t.bold(title);

    let (caption, tone) = match &s.status {
        Some(status) if status.running() => {
            if active(status) {
                (activity_caption(status), Tone::Accent)
            } else {
                ("Idle".to_string(), Tone::Muted)
            }
        }
        Some(_) => ("Not running".to_string(), Tone::Error),
        None => ("No data yet".to_string(), Tone::Muted)
    };
    let caption = t.text(&caption, CAPTION_PX);
    t.tone(caption, tone);

    let words = t.column(TIGHT_GAP, &[title, caption]);
    t.grow(words);
    let glyph = t.icon("server", HEADER_ICON_PX);
    t.tone(glyph, tone);
    t.row(ROW_GAP, &[glyph, words])
}

/// Whether the server serves at least one request right now.
fn active(status: &Status) -> bool {
    status.number("IN_FLIGHT") > 0.0 || status.number("QUEUED") > 0.0
}

/// The activity caption: how many chats run right now, and how many wait.
fn activity_caption(status: &Status) -> String {
    let chats = status.number("IN_FLIGHT") as u32;
    let queued = status.number("QUEUED") as u32;
    let plural = if chats == 1 { "chat" } else { "chats" };
    let mut text = format!("Working · {chats} {plural}");
    if queued > 0 {
        let kind = if queued == 1 { "request" } else { "requests" };
        text.push_str(&format!(" · {queued} {kind} queued"));
    }
    text
}

/// The status rows of the server in one group: what runs, how fast it
/// serves, and the load its KV pool carries. The NPU row is last, and the
/// sidecar list sits under it when the chevron opens it.
fn status_group(t: &mut Tree, status: &Status, npu_open: bool) -> u32 {
    let mut rows = vec![
        line(t, "package", "Model", or_dash(status.get("MODEL"))),
        line(t, "info", "Version", or_dash(status.get("VERSION"))),
        line(t, "workflow", "In flight", or_zero(status.get("IN_FLIGHT"))),
        line(t, "hourglass", "Queued", or_zero(status.get("QUEUED"))),
        line(t, "clock", "Busy for", &busy_text(status)),
        line(t, "messages", "Chats at once", or_zero(status.get("SLOTS"))),
        line(t, "zap", "Decode", &rate_now(status, "DECODE_TOK_S")),
        line(t, "gauge", "Prefill", &rate_now(status, "PROMPT_TOK_S")),
        line(t, "list", "Requests", &counter_grouped(status, "REQUESTS")),
        line(t, "memory", "KV cache", &kv_share(status)),
        line(t, "search", "Search", or_dash(status.get("SEARCH"))),
        npu_row(t, status, npu_open),
    ];
    if npu_open {
        rows.push(sidecar_grid(t, status));
    }
    t.group(&rows)
}

/// The NPU sidecar row: the count with a chevron, and the names of the
/// sidecars when the chevron opens the list.
fn npu_row(t: &mut Tree, status: &Status, open: bool) -> u32 {
    let sidecars = status.get("NPU");
    let count = if sidecars.is_empty() {
        "0".to_string()
    } else {
        (sidecars.split(',').count()).to_string()
    };

    let glyph = t.icon("cpu", ICON_PX);
    t.tone(glyph, Tone::Muted);
    let label = t.text("NPU sidecars", 0.0);
    t.tone(label, Tone::Muted);
    t.node(label).action = "npu".into();
    let spacer = t.add(K::Spacer, "");
    let count = t.text(&count, 0.0);
    t.node(count).action = "npu".into();
    let chevron = t.icon(if open { "chevron-up" } else { "chevron-down" }, ICON_PX);
    t.tone(chevron, Tone::Muted);
    t.node(chevron).action = "npu".into();

    let row = t.row(ROW_GAP, &[glyph, label, spacer, count, chevron]);
    t.grow(row);
    row
}

/// The sidecar names under an opened NPU row: an indented grid, two
/// names to a line, so the whole list stays inside the panel.
fn sidecar_grid(t: &mut Tree, status: &Status) -> u32 {
    let names: Vec<u32> = status
        .get("NPU")
        .split(',')
        .filter(|name| !name.is_empty())
        .map(|name| t.text(name, SIDECAR_PX))
        .collect();
    let grid = t.grid(2, TIGHT_GAP, &names);
    let step = t.indent(INDENT_PX);
    t.row(ROW_GAP, &[step, grid])
}

/// The model tab: what the loaded model is and what it carries — its
/// context occupancy, its drafter, and the compactions its KV pool went
/// through.
fn model_group(t: &mut Tree, status: &Status) -> u32 {
    let rows = vec![
        line(t, "package", "Model", or_dash(status.get("MODEL"))),
        line(t, "layers", "Context", &context_used(status)),
        line(t, "memory", "KV dtype", or_dash(status.get("KV_TYPE"))),
        line(t, "eye", "Vision", &vision_text(status)),
        line(t, "bolt", "Drafter", &drafter_text(status)),
        line(t, "sparkles", "Generated", &generated(status)),
        line(t, "tiles", "Compactions", &compactions_text(status)),
    ];
    t.group(&rows)
}

/// The context a conversation holds right now, beside the window the model
/// carries: the live positions over the most one request may use. The KV pool
/// is a separate figure and lives on the status tab.
fn context_used(status: &Status) -> String {
    let window = status.number("CONTEXT");
    if window <= 0.0 {
        return "—".to_string();
    }
    let used = status.number("CONTEXT_USED");
    if used <= 0.0 {
        return format!("{} positions", grouped(&window.to_string()));
    }
    format!(
        "{} / {} positions",
        grouped(&used.to_string()),
        grouped(&window.to_string())
    )
}

/// The speculative drafter with the share of its tokens the engine
/// accepted, such as `mtp · 62%`.
fn drafter_text(status: &Status) -> String {
    let drafter = status.get("DRAFTER");
    if drafter.is_empty() {
        return "—".to_string();
    }
    let proposed = status.number("DRAFT_TOTAL");
    let accepted = status.number("DRAFT_ACCEPTED");
    if proposed <= 0.0 {
        return drafter.to_string();
    }
    format!("{drafter} · {:.0}%", accepted / proposed * 100.0)
}

/// The compaction count with the moment of the newest one, when the widget
/// timer saw it happen.
fn compactions_text(status: &Status) -> String {
    let count = status.number("COMPACT");
    if count <= 0.0 {
        return "none yet".to_string();
    }
    let count = grouped(&count.to_string());
    let ms = status.get("COMPACT_MS").parse::<u64>().unwrap_or(0);
    if ms > 0 {
        format!(
            "{count} · {} ago",
            ago(host::now_unix_ms().saturating_sub(ms))
        )
    } else {
        count
    }
}

/// How long the oldest request in flight has been running.
fn busy_text(status: &Status) -> String {
    if !active(status) {
        return "—".to_string();
    }
    let secs = status.number("BUSY_FOR");
    if secs < 1.0 {
        return "just now".to_string();
    }
    if secs < 60.0 {
        format!("{secs:.0} s")
    } else if secs < 3600.0 {
        format!("{:.0} min", secs / 60.0)
    } else {
        format!("{:.0} h", secs / 3600.0)
    }
}

/// Whether the vision tower carries the model.
fn vision_text(status: &Status) -> String {
    if status.get("VISION") == "1" {
        "in use".to_string()
    } else {
        "not in use".to_string()
    }
}

/// The quiet hint for a tab that has no status yet.
fn no_data(t: &mut Tree) -> u32 {
    let hint = t.text("No data yet", CAPTION_PX);
    t.tone(hint, Tone::Muted);
    hint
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

/// A rate that reads as a dash while the server serves no request: the
/// server's own rate is a lifetime average and stale once idle.
fn rate_now(status: &Status, key: &str) -> String {
    if active(status) {
        rate(status.get(key))
    } else {
        "—".to_string()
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

/// A counter grouped with thousands separators, or a dash when unknown.
fn counter_grouped(status: &Status, key: &str) -> String {
    let grouped = grouped(status.get(key));
    if grouped.is_empty() {
        "—".to_string()
    } else {
        grouped
    }
}

/// "Updated … ago", or a warning when the data stopped coming.
fn footer(t: &mut Tree, s: &State) -> u32 {
    let age = match &s.status {
        Some(status) => host::now_unix_ms().saturating_sub(status.updated_ms()),
        None => 0
    };
    let note = s.note.as_str();
    let have_status = s.status.is_some();

    let had_note = !note.is_empty();
    let summary = if had_note {
        note.to_string()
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

/// The panel: the header, the segmented tabs, the active tab's body and the
/// footer.
fn panel(s: &State) -> ui::View {
    let mut t = Tree::default();
    let choice = tab_choice(&mut t, s.panel_tab, "panel");
    let mut rows = vec![header(&mut t, s), choice];
    match s.panel_tab {
        Tab::Status => {
            if let Some(status) = &s.status {
                rows.push(status_group(&mut t, status, s.npu_open));
            }
        }
        Tab::Model => {
            if let Some(status) = &s.status {
                rows.push(model_group(&mut t, status));
            }
        }
        Tab::Log => rows.push(log_panel(&mut t, s))
    }
    rows.push(footer(&mut t, s));
    let root = t.column(SECTION_GAP, &rows);
    t.view(root, "")
}

/// The panel's log tab: the newest entries that fit the panel's budget,
/// each toned by its level and cut to one clean line, so the tail reads
/// as a list and never wraps into noise.
fn log_panel(t: &mut Tree, s: &State) -> u32 {
    let budget = PANEL_HEIGHT_PX - LOG_PANEL_CHROME_PX;
    let mut used = 0.0;
    let mut rows: Vec<u32> = Vec::new();
    for line in s.log.lines().rev() {
        let entry = level_prefix(line);
        let height = LOG_PANEL_LINE_PX + TIGHT_GAP;
        if !rows.is_empty() && used + height > budget {
            break;
        }
        used += height;
        let text = truncate(&entry.text, LOG_PANEL_CHARS);
        let node = t.text(&text, CAPTION_PX);
        t.tone(node, entry.tone);
        rows.push(node);
    }

    if rows.is_empty() {
        let hint = t.text("No log yet", CAPTION_PX);
        t.tone(hint, Tone::Muted);
        return t.column(TIGHT_GAP, &[hint]);
    }

    rows.reverse();
    t.column(TIGHT_GAP, &rows)
}

/// The entry text cut to one line: whole characters, an ellipsis at the end.
fn truncate(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    let mut cut: String = value.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

/// The desktop widget: the segmented tabs, the active half and the footer.
fn desktop(s: &State, context: &ui::Context) -> ui::View {
    let mut t = Tree::default();
    let choice = tab_choice(&mut t, s.tab, "widget");
    let body = match s.tab {
        Tab::Status => status_body(&mut t, s, context),
        Tab::Model => match &s.status {
            Some(status) => model_group(&mut t, status),
            None => no_data(&mut t)
        },
        Tab::Log => log_body(&mut t, &s.log, context.height)
    };
    let footer = footer(&mut t, s);
    let root = t.column(ROW_GAP, &[choice, body, footer]);
    t.view(root, "")
}

/// The segmented control that switches a surface between status and log.
/// `prefix` keeps the widget's and the panel's controls apart.
fn tab_choice(t: &mut Tree, tab: Tab, prefix: &str) -> u32 {
    let node = t.add(K::Choice, "");
    let n = t.node(node);
    n.id = format!("{prefix}-tab");
    n.action = format!("{prefix}-tab");
    n.options = vec![
        ui::OptionItem {
            value: "status".into(),
            label: "Status".into()
        },
        ui::OptionItem {
            value: "model".into(),
            label: "Model".into()
        },
        ui::OptionItem {
            value: "log".into(),
            label: "Log".into()
        },
    ];
    n.index = match tab {
        Tab::Status => 0,
        Tab::Model => 1,
        Tab::Log => 2
    };
    node
}

/// The status half of the widget: one large glanceable number, the model
/// under it, a grid of tiles and the KV meter.
fn status_body(t: &mut Tree, s: &State, context: &ui::Context) -> u32 {
    let mut rows = Vec::new();

    let (hero, unit, tone) = match &s.status {
        Some(status) if status.running() => {
            let decode = status.number("DECODE_AVG_TOK_S");
            if decode > 0.0 {
                (format!("{decode:.0}"), "tok/s", Tone::Success)
            } else if active(status) {
                ("Working".to_string(), "", Tone::Success)
            } else {
                ("Idle".to_string(), "", Tone::Muted)
            }
        }
        Some(_) => ("Down".to_string(), "", Tone::Error),
        None => ("No data".to_string(), "", Tone::Muted)
    };

    let hero = t.text(&hero, HERO_PX);
    t.bold(hero);
    t.tone(hero, tone);
    let mut hero_row = vec![hero];
    if !unit.is_empty() {
        let unit = t.text(unit, VALUE_PX);
        t.tone(unit, Tone::Muted);
        hero_row.push(unit);
    }
    rows.push(t.row(TIGHT_GAP, &hero_row));

    let caption = match &s.status {
        Some(status) => format!(
            "{} · v{}",
            or_dash(status.get("MODEL")),
            or_dash(status.get("VERSION"))
        ),
        None => "Waiting for the status files".to_string()
    };
    let caption = t.text(&caption, CAPTION_PX);
    t.tone(caption, Tone::Muted);
    rows.push(caption);

    if let Some(status) = &s.status {
        let cols = if context.width >= 280.0 || context.width == 0.0 {
            2
        } else {
            1
        };
        let kv = tile(&mut *t, "memory", "KV cache", &kv_share(status));
        let chats = tile(&mut *t, "messages", "Chats", &chats(status));
        let queued = tile(
            &mut *t,
            "hourglass",
            "Queued",
            or_zero(status.get("QUEUED"))
        );
        let generated = tile(&mut *t, "sparkles", "Generated", &generated(status));
        let tiles = t.grid(cols, ROW_GAP, &[kv, chats, queued, generated]);
        rows.push(tiles);
        rows.push(meter_row(&mut *t, status, context.width));
    }

    t.column(ROW_GAP, &rows)
}

/// One stat tile: an icon beside a muted label, over its bold value.
fn tile(t: &mut Tree, icon: &str, label: &str, value: &str) -> u32 {
    let glyph = t.icon(icon, TILE_ICON_PX);
    t.tone(glyph, Tone::Muted);
    let label = t.text(label, CAPTION_PX);
    t.tone(label, Tone::Muted);
    let head = t.row(TIGHT_GAP, &[glyph, label]);
    let value = t.text(value, VALUE_PX);
    t.bold(value);
    t.column(TIGHT_GAP, &[head, value])
}

/// The KV meter under the tiles, as wide as the widget leaves.
fn meter_row(t: &mut Tree, status: &Status, width: f32) -> u32 {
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
    n.style.width = if width > 0.0 {
        (width - 40.0).clamp(120.0, METER_MAX_PX)
    } else {
        METER_MAX_PX
    };
    n.hint = format!(
        "KV cache: {} of {} positions",
        grouped(&used.to_string()),
        grouped(&total.to_string())
    );
    let row = t.row(0.0, &[node]);
    t.grow(row);
    row
}

/// The chats tile: in flight over the slots.
fn chats(status: &Status) -> String {
    format!(
        "{} / {}",
        or_zero(status.get("IN_FLIGHT")),
        or_dash(status.get("SLOTS"))
    )
}

/// The generated counter, or a dash.
fn generated(status: &Status) -> String {
    let generated = grouped(status.get("GENERATED"));
    if generated.is_empty() {
        "—".to_string()
    } else {
        generated
    }
}

/// The log half of the widget: the newest lines, each toned by its level.
/// The count adapts to the widget height; 0 means the host sizes the
/// widget by its content.
fn log_body(t: &mut Tree, log: &str, height: f32) -> u32 {
    let lines: Vec<&str> = log.lines().collect();
    if lines.is_empty() {
        let hint = t.text("No log yet", CAPTION_PX);
        t.tone(hint, Tone::Muted);
        return t.column(TIGHT_GAP, &[hint]);
    }

    let shown = if height == 0.0 {
        LOG_LINES_SIZED
    } else {
        (((height - LOG_CHROME_PX) / LOG_ENTRY_PX).floor() as usize).clamp(3, LOG_LINES_MAX)
    }
    .min(lines.len());

    let rows = lines
        .iter()
        .rev()
        .take(shown)
        .rev()
        .map(|line| {
            let entry = level_prefix(line);
            let text = truncate(&entry.text, WIDGET_LOG_CHARS);
            let node = t.text(&text, CAPTION_PX);
            t.tone(node, entry.tone);
            node
        })
        .collect::<Vec<u32>>();

    t.column(TIGHT_GAP, &rows)
}

/// One log line split into its text and its level tone.
struct LogEntry {
    /// The text without the level prefix.
    text: String,
    /// The Mandara tone for the line.
    tone: Tone
}

/// Split a widget log line into its text and tone by its level prefix.
fn level_prefix(line: &str) -> LogEntry {
    let (prefix, rest) = line.split_once(' ').unwrap_or(("", line));
    let tone = match prefix.trim() {
        "\u{2716}" => Tone::Error,
        "\u{25b2}" => Tone::Warning,
        "\u{25cf}" => Tone::Success,
        _ => Tone::Muted
    };
    LogEntry {
        text: rest.trim().to_string(),
        tone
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
                Surface::Panel => Some(panel(&s)),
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
                with(|s| s.panel_tab = tab_of(&choice));
            }
            ("npu", Value::Activate) => {
                with(|s| s.npu_open = !s.npu_open);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn status_with(pairs: &[(&str, &str)]) -> Status {
        let text = pairs
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join("\n");
        Status::parse(&text)
    }

    #[test]
    fn the_context_row_shows_the_live_positions_over_the_window() {
        let status = status_with(&[("CONTEXT_USED", "74444"), ("CONTEXT", "262144")]);
        assert_eq!(context_used(&status), "74,444 / 262,144 positions");
    }

    #[test]
    fn the_context_row_shows_only_the_window_when_no_context_is_held() {
        let status = status_with(&[("CONTEXT", "262144")]);
        assert_eq!(context_used(&status), "262,144 positions");
    }

    #[test]
    fn the_context_row_dashes_an_unknown_window() {
        let status = status_with(&[]);
        assert_eq!(context_used(&status), "—");
    }

    #[test]
    fn the_bar_shows_the_lifetime_average_while_it_serves() {
        let status = status_with(&[("IN_FLIGHT", "1"), ("DECODE_AVG_TOK_S", "86.0")]);
        assert_eq!(running_label(&status), "86 tok/s");
    }

    #[test]
    fn the_bar_shows_working_while_it_has_served_nothing_yet() {
        let status = status_with(&[("IN_FLIGHT", "1"), ("DECODE_AVG_TOK_S", "0")]);
        assert_eq!(running_label(&status), "working");
    }

    #[test]
    fn the_bar_shows_idle_while_the_server_waits() {
        let status = status_with(&[("IN_FLIGHT", "0"), ("DECODE_AVG_TOK_S", "86.0")]);
        assert_eq!(running_label(&status), "idle");
    }

    #[test]
    fn the_drafter_row_carries_the_accepted_share() {
        let status = status_with(&[
            ("DRAFTER", "mtp"),
            ("DRAFT_TOTAL", "100"),
            ("DRAFT_ACCEPTED", "62")
        ]);
        assert_eq!(drafter_text(&status), "mtp · 62%");
    }

    #[test]
    fn the_drafter_row_drops_the_share_when_nothing_was_drafted() {
        let status = status_with(&[("DRAFTER", "mtp")]);
        assert_eq!(drafter_text(&status), "mtp");
    }

    #[test]
    fn the_drafter_row_dashes_a_missing_drafter() {
        let status = status_with(&[]);
        assert_eq!(drafter_text(&status), "—");
    }

    #[test]
    fn the_compactions_row_names_none_until_one_happens() {
        let status = status_with(&[]);
        assert_eq!(compactions_text(&status), "none yet");
    }

    #[test]
    fn the_compactions_row_shows_the_count_without_a_moment() {
        let status = status_with(&[("COMPACT", "38"), ("COMPACT_MS", "0")]);
        assert_eq!(compactions_text(&status), "38");
    }

    #[test]
    fn the_busy_row_dashes_an_idle_server() {
        let status = status_with(&[("IN_FLIGHT", "0"), ("QUEUED", "0")]);
        assert_eq!(busy_text(&status), "—");
    }

    #[test]
    fn the_busy_row_reads_the_age_of_the_oldest_request() {
        let status = status_with(&[("IN_FLIGHT", "1"), ("BUSY_FOR", "75")]);
        assert_eq!(busy_text(&status), "1 min");
    }
}
