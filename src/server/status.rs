// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Status — the CLI itself, the machine, the server, and the loaded models
//! with the memory each takes.

use std::{collections::HashMap, process::Command};

use comfy_table::{Cell, Color, ContentArrangement, Table, presets};
use serde::Serialize;

use crate::{
    cli::{
        output::{ColorScheme, field, fmt_count, fmt_num},
        report::{SCHEMA_VERSION, Warning, WarningCode}
    },
    config::Config,
    error::{AppError, AppResult},
    podman::container_env,
    registry::models::ModelKey,
    server::{
        HFS_SEARCH_CONTAINER, container_running, last_used_model, running_model_key,
        server_without_checkpoint
    },
    system::{
        check::{MachineCheck, Requirement, State},
        machine::MachineInfo
    },
    weights::freshness_for
};

/// Status output structure.
#[derive(Debug, Clone)]
pub struct StatusOutput {
    pub model:                  Option<ModelKey>,
    pub container_status:       String,
    pub version:                Option<String>,
    pub port:                   u16,
    pub last_used:              Option<ModelKey>,
    pub context:                Option<u64>,
    pub context_used_positions: Option<u64>,
    pub vision:                 Option<bool>,
    pub slots:                  Option<u32>,
    pub in_flight:              Option<u32>,
    pub queued:                 Option<u32>,
    pub decode_tok_s:           Option<f64>,
    pub prompt_tok_s:           Option<f64>,
    pub prompt_tokens_total:    Option<f64>,
    pub generated_tokens_total: Option<f64>,
    pub decode_seconds_total:   Option<f64>,
    pub prompt_seconds_total:   Option<f64>,
    pub requests_total:         Option<u64>,
    pub busy_for_s:             Option<f64>,
    pub drafter:                Option<String>,
    pub draft_tokens_total:     Option<f64>,
    pub draft_accepted_total:   Option<f64>,
    pub compact_total:          Option<u64>,
    pub kv_cache_type:          Option<String>,
    pub kv_pool_positions:      Option<u64>,
    pub kv_used_positions:      Option<u64>,
    pub npu_sidecars:           Vec<String>,
    pub weights_freshness:      Option<String>,
    pub update_hint:            Option<String>,
    pub search_status:          SearchStatus
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchStatus {
    Running,
    Stopped,
    NotSetup
}

impl StatusOutput {
    /// The status of a server nothing runs on: no model, no counters.
    ///
    /// The callers that show a running server take this and fill in what
    /// they know.
    ///
    /// # Arguments
    ///
    /// * `port` — the port the server answers on.
    fn idle(port: u16) -> Self {
        Self {
            model: None,
            container_status: String::new(),
            version: None,
            port,
            last_used: last_used_model(),
            context: None,
            context_used_positions: None,
            vision: None,
            slots: None,
            in_flight: None,
            queued: None,
            decode_tok_s: None,
            prompt_tok_s: None,
            prompt_tokens_total: None,
            generated_tokens_total: None,
            decode_seconds_total: None,
            prompt_seconds_total: None,
            requests_total: None,
            busy_for_s: None,
            drafter: None,
            draft_tokens_total: None,
            draft_accepted_total: None,
            compact_total: None,
            kv_cache_type: None,
            kv_pool_positions: None,
            kv_used_positions: None,
            npu_sidecars: Vec::new(),
            weights_freshness: None,
            update_hint: None,
            search_status: search_status()
        }
    }
}

/// The status of a server that runs the NPU models alone.
fn npu_only_status(key: ModelKey, status: &str, port: u16, sidecars: Vec<String>) -> StatusOutput {
    let mut output = StatusOutput::idle(port);
    output.model = Some(key);
    output.container_status = format!("NPU-only ({status})");
    output.npu_sidecars = sidecars;

    output
}

/// The status of a server that runs the full model.
async fn running_status(
    config: &Config,
    key: ModelKey,
    status: String,
    port: u16,
    api_key: &str
) -> AppResult<StatusOutput> {
    let health = query_health(port, api_key).await?;
    let metrics = query_metrics(port, api_key).await?;
    let context_used = query_slots(port, api_key).await.unwrap_or(None);

    let version = container_env(key.container_name())?
        .into_iter()
        .find(|line| line.starts_with("HALOGEN_IMAGE_VERSION="))
        .and_then(|line| {
            line.strip_prefix("HALOGEN_IMAGE_VERSION=")
                .map(String::from)
        });

    let sidecars = crate::server::served_sidecars(config).await?;

    let mut output = StatusOutput::idle(port);
    output.model = Some(key);
    output.container_status = status;
    output.version = version;
    output.context = health.context;
    output.context_used_positions = context_used;
    output.vision = health.vision;
    output.slots = health.slots;
    output.in_flight = health.in_flight;
    output.queued = health.queued;
    output.decode_tok_s = metrics.decode_tok_s;
    output.prompt_tok_s = metrics.prompt_tok_s;
    output.prompt_tokens_total = metrics.prompt_tokens_total;
    output.generated_tokens_total = metrics.generated_tokens_total;
    output.decode_seconds_total = metrics.decode_seconds_total;
    output.prompt_seconds_total = metrics.prompt_seconds_total;
    output.requests_total = metrics.requests_total;
    output.busy_for_s = metrics.busy_for_s;
    output.drafter = health.drafter;
    output.draft_tokens_total = metrics.draft_tokens_total;
    output.draft_accepted_total = metrics.draft_accepted_total;
    output.compact_total = metrics.compact_total;
    output.kv_cache_type = health.kv_cache_type;
    output.kv_pool_positions = health.kv_pool_positions;
    output.kv_used_positions = metrics.kv_used_positions;
    output.npu_sidecars = sidecars;
    output.weights_freshness =
        freshness_for(config, key, &crate::registry::model_dir(key, config))?;

    Ok(output)
}

/// The status of a machine where no model runs.
fn stopped_status(port: u16) -> StatusOutput {
    let mut output = StatusOutput::idle(port);
    output.container_status = "not running".to_string();

    output
}

/// The report for a server that does not run.
///
/// # Arguments
///
/// * `config` — the configuration the update hint comes from.
/// * `port` — the port the server would answer on.
/// * `installed_version` — the version the local image carries.
fn stopped_report(config: &Config, port: u16, installed_version: Option<String>) -> StatusOutput {
    let mut output = stopped_status(port);
    output.version = installed_version;
    output.update_hint = image_update_hint(config);

    output
}

/// The status of a server that answers without any model loaded.
fn bare_server_status(port: u16, status: &str) -> StatusOutput {
    let mut output = StatusOutput::idle(port);
    output.container_status = format!("running without a model ({status})");

    output
}

/// Get server status.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn server_status(config: &Config) -> AppResult<StatusOutput> {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let installed_version = config
        .halogen_image
        .as_deref()
        .and_then(|image| crate::config::images::image_version_local(image).ok());

    let Some(key) = running_model_key()? else {
        return Ok(stopped_report(config, port, installed_version));
    };

    let container = key.container_name();
    let status = container_status(container)?;

    if status.is_empty() {
        return Ok(stopped_report(config, port, installed_version));
    }

    if server_without_checkpoint(container) {
        let sidecars = crate::server::served_sidecars(config).await?;
        let mut output = if sidecars.is_empty() {
            bare_server_status(port, &status)
        } else {
            npu_only_status(key, &status, port, sidecars)
        };
        output.version = installed_version;
        output.update_hint = image_update_hint(config);
        return Ok(output);
    }

    let mut output = running_status(config, key, status, port, &api_key).await?;
    output.update_hint = image_update_hint(config);
    Ok(output)
}

/// The image update the upstream registry carries over the configured image.
///
/// The single source of the verdict lives in the registry; the status only
/// renders it.
fn image_update_hint(config: &Config) -> Option<String> {
    crate::registry::upstream::engine_update(config).available()
}

fn container_status(name: &str) -> AppResult<String> {
    let output = Command::new("podman")
        .args([
            "ps",
            "--format",
            "{{.Status}}",
            "--filter",
            &format!("name=^{name}$")
        ])
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[derive(Debug)]
struct HealthResponse {
    context:           Option<u64>,
    vision:            Option<bool>,
    slots:             Option<u32>,
    in_flight:         Option<u32>,
    queued:            Option<u32>,
    drafter:           Option<String>,
    kv_cache_type:     Option<String>,
    kv_pool_positions: Option<u64>
}

async fn query_health(port: u16, api_key: &str) -> AppResult<HealthResponse> {
    let url = format!("http://127.0.0.1:{port}/health");
    let client = crate::http::client()?;
    let response = crate::http::get(&client, &url, api_key).await?;
    if !response.status().is_success() {
        return Err(AppError::NetworkError {
            message: format!("Health check failed: {}", response.status())
        });
    }

    let json: serde_json::Value = response.json().await?;

    Ok(HealthResponse {
        context:           json.get("context").and_then(serde_json::Value::as_u64),
        vision:            json
            .get("vision")
            .and_then(|v| v.get("enabled"))
            .and_then(serde_json::Value::as_bool),
        slots:             json
            .get("slots")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        in_flight:         json
            .get("in_flight")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        queued:            json
            .get("queued")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        drafter:           json
            .get("drafter_default")
            .and_then(serde_json::Value::as_str)
            .map(String::from),
        kv_cache_type:     json
            .get("kv_cache")
            .and_then(|v| v.as_str())
            .map(String::from),
        kv_pool_positions: json
            .get("kv_pool_positions")
            .and_then(serde_json::Value::as_u64)
    })
}

/// The largest context the engine's slots hold right now, in positions, or
/// `None` when the engine reports no per-slot context.
///
/// This is the live context a conversation occupies, distinct from the KV
/// pool: the pool is the shared storage, the context is what a slot fills.
async fn query_slots(port: u16, api_key: &str) -> AppResult<Option<u64>> {
    let url = format!("http://127.0.0.1:{port}/slots");
    let client = crate::http::client()?;
    let response = crate::http::get(&client, &url, api_key).await?;
    if !response.status().is_success() {
        return Err(AppError::NetworkError {
            message: format!("Slot check failed: {}", response.status())
        });
    }
    let json: serde_json::Value = response.json().await?;
    let busiest = json.as_array().and_then(|slots| {
        slots
            .iter()
            .filter_map(|slot| slot.get("n_past").and_then(serde_json::Value::as_u64))
            .max()
    });
    Ok(busiest)
}

#[derive(Debug)]
struct MetricsResponse {
    decode_tok_s:           Option<f64>,
    prompt_tok_s:           Option<f64>,
    prompt_tokens_total:    Option<f64>,
    generated_tokens_total: Option<f64>,
    decode_seconds_total:   Option<f64>,
    prompt_seconds_total:   Option<f64>,
    requests_total:         Option<u64>,
    busy_for_s:             Option<f64>,
    draft_tokens_total:     Option<f64>,
    draft_accepted_total:   Option<f64>,
    compact_total:          Option<u64>,
    kv_used_positions:      Option<u64>
}

/// The KV pool counters that count compaction events: a move, a pack, a
/// grow, or a relocation of positions inside the pool.
const COMPACT_COUNTERS: [&str; 4] = [
    "halogen:kv_pool_moves_total",
    "halogen:kv_pool_packs_total",
    "halogen:kv_pool_grows_total",
    "halogen:kv_pool_relocations_total"
];

async fn query_metrics(port: u16, api_key: &str) -> AppResult<MetricsResponse> {
    let url = format!("http://127.0.0.1:{port}/metrics");
    let client = crate::http::client()?;
    let response = crate::http::get(&client, &url, api_key).await?;
    if !response.status().is_success() {
        return Ok(MetricsResponse {
            decode_tok_s:           None,
            prompt_tok_s:           None,
            prompt_tokens_total:    None,
            generated_tokens_total: None,
            decode_seconds_total:   None,
            prompt_seconds_total:   None,
            requests_total:         None,
            busy_for_s:             None,
            draft_tokens_total:     None,
            draft_accepted_total:   None,
            compact_total:          None,
            kv_used_positions:      None
        });
    }

    let text = response.text().await?;
    let mut metrics = HashMap::new();

    for line in text.lines() {
        if line.starts_with("llamacpp:") || line.starts_with("halogen:") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                metrics.insert(parts[0].to_string(), parts[1].to_string());
            }
        }
    }

    let gt = metrics
        .get("llamacpp:tokens_predicted_total")
        .and_then(|s| s.parse::<f64>().ok());
    let gs = metrics
        .get("llamacpp:tokens_predicted_seconds_total")
        .and_then(|s| s.parse::<f64>().ok());
    let pt = metrics
        .get("llamacpp:prompt_tokens_total")
        .and_then(|s| s.parse::<f64>().ok());
    let ps = metrics
        .get("llamacpp:prompt_seconds_total")
        .and_then(|s| s.parse::<f64>().ok());
    let kv_used = metrics
        .get("llamacpp:kv_cache_tokens")
        .and_then(|s| s.parse().ok());
    let requests = metrics
        .get("halogen:requests_total")
        .and_then(|s| s.parse().ok());
    let busy_for = metrics
        .get("halogen:busy_for_seconds")
        .and_then(|s| s.parse().ok());
    let draft_total = metrics
        .get("halogen:draft_tokens_total")
        .and_then(|s| s.parse().ok());
    let draft_accepted = metrics
        .get("halogen:draft_tokens_accepted_total")
        .and_then(|s| s.parse().ok());
    let mut found = false;
    let mut compact = 0u64;
    for key in COMPACT_COUNTERS {
        if let Some(value) = metrics.get(key).and_then(|s| s.parse::<u64>().ok()) {
            found = true;
            compact += value;
        }
    }

    Ok(MetricsResponse {
        decode_tok_s:           gt
            .zip(gs)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        prompt_tok_s:           pt
            .zip(ps)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        decode_seconds_total:   gs,
        prompt_seconds_total:   ps,
        prompt_tokens_total:    pt,
        generated_tokens_total: gt,
        requests_total:         requests,
        busy_for_s:             busy_for,
        draft_tokens_total:     draft_total,
        draft_accepted_total:   draft_accepted,
        compact_total:          found.then_some(compact),
        kv_used_positions:      kv_used
    })
}

fn search_status() -> SearchStatus {
    if container_running(HFS_SEARCH_CONTAINER) {
        SearchStatus::Running
    } else if crate::server::container_exists(HFS_SEARCH_CONTAINER) {
        SearchStatus::Stopped
    } else {
        SearchStatus::NotSetup
    }
}

/// Print status in human-readable format.
/// Say how long ago the registry was checked, in the unit that reads best.
///
/// # Arguments
///
/// * `minutes` — the minutes since the check.
fn checked_ago(minutes: u64) -> String {
    match minutes {
        0 => "checked just now".to_string(),
        1 => "checked 1 minute ago".to_string(),
        2..=59 => format!("checked {minutes} minutes ago"),
        60..=119 => "checked 1 hour ago".to_string(),
        120..=1439 => format!("checked {} hours ago", minutes / 60),
        1440..=2879 => "checked 1 day ago".to_string(),
        _ => format!("checked {} days ago", minutes / 1440)
    }
}

/// The age of the last registry check, in the words the status uses.
fn update_checked_text() -> String {
    crate::registry::upstream::load_cache().map_or_else(
        || "never checked".to_string(),
        |cache| {
            let minutes = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |now| now.as_secs().saturating_sub(cache.fetched_at) / 60);
            checked_ago(minutes)
        }
    )
}

/// The age of the last registry check, in minutes, for the machine-readable
/// report. `None` when the registry was never checked.
fn update_checked_minutes() -> Option<u64> {
    let cache = crate::registry::upstream::load_cache()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |moment| moment.as_secs());
    Some(now.saturating_sub(cache.fetched_at) / 60)
}

/// Print the section about the CLI itself: the version and the install.
pub fn print_cli(colors: &ColorScheme) {
    println!(
        "{}",
        colors.colorize("bold", &format!("xenon {}", env!("CARGO_PKG_VERSION")))
    );

    let install = crate::dev::install::installed_path().display().to_string();
    let stale = crate::dev::install::staleness();
    let mark = if stale.is_none() {
        colors.colorize("green", "●")
    } else {
        colors.colorize("yellow", "▲")
    };
    let value = stale.map_or_else(
        || format!("{install} · up to date"),
        |reason| format!("{install} · {reason}")
    );
    crate::cli::output::field("Install", &format!("{mark} {value}"));
}

/// The memory the engine and the NPU service take, in kibibytes.
#[derive(Debug, Default, PartialEq, Eq)]
struct ServiceMemory {
    engine: Option<u64>,
    npu:    Option<u64>
}

/// The memory each service of a container takes right now.
fn container_memory(container: &str) -> ServiceMemory {
    let Ok(output) = Command::new("podman")
        .args(["top", container, "-o", "rss,comm"])
        .output()
    else {
        return ServiceMemory::default();
    };
    if !output.status.success() {
        return ServiceMemory::default();
    }
    parse_container_top(&String::from_utf8_lossy(&output.stdout))
}

/// Split the `podman top` lines into the engine and the NPU service memory.
fn parse_container_top(text: &str) -> ServiceMemory {
    let mut memory = ServiceMemory::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(rss), Some(command)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Ok(rss) = rss.parse::<u64>() else {
            continue;
        };
        if command.starts_with("flash_serve") {
            memory.engine = Some(memory.engine.unwrap_or(0) + rss);
        } else if command.starts_with("halogen-npu") {
            memory.npu = Some(memory.npu.unwrap_or(0) + rss);
        }
    }
    memory
}

/// The size cell of a models row: the gibibytes, or a dash when unknown.
fn size_cell(gib: Option<f64>) -> Cell {
    gib.map_or_else(
        || Cell::new("—").fg(Color::DarkGrey),
        |gib| Cell::new(format!("{gib:.1} GiB")).fg(Color::Green)
    )
}

/// The kibibytes as a size the user reads.
fn memory_text(kib: u64) -> String {
    format!(
        "{:.1} GiB",
        crate::weights::gibibytes(kib.saturating_mul(1024))
    )
}

/// The memory cell of a models row: the size, or a dash when unknown.
fn memory_cell(kib: Option<u64>) -> Cell {
    kib.map_or_else(
        || Cell::new("—").fg(Color::DarkGrey),
        |kib| Cell::new(memory_text(kib)).fg(Color::Green)
    )
}

impl StatusOutput {
    /// Print the report.
    ///
    /// # Arguments
    ///
    /// * `colors` — the colour scheme the terminal uses.
    /// * `detailed` — whether to include the raw token and sidecar counters.
    pub fn print(&self, colors: &ColorScheme, detailed: bool) {
        self.print_table(colors, detailed);
        self.print_models(colors);
        self.print_next_step();
    }

    /// Whether the server container runs at all.
    ///
    /// An empty status means the container was gone by the time its status was
    /// read, which is a server that does not run.
    fn is_running(&self) -> bool {
        !self.container_status.is_empty() && !self.container_status.starts_with("not running")
    }

    /// Print the server report as a flat list of fields.
    fn print_table(&self, colors: &ColorScheme, detailed: bool) {
        println!(
            "{}  {}",
            colors.colorize("bold", "Server"),
            self.server_state(colors)
        );

        field("Version", &self.version_line(colors));

        if self.is_running() {
            if let Some(text) = self.context_line() {
                field("Context", &text);
            }
            if let Some(text) = self.chats_line(colors) {
                field("Chats", &text);
            }
            if let Some(text) = self.decode_line(colors) {
                field("Decode", &text);
            }
            if let Some(text) = self.served_line(colors) {
                field("Served", &text);
            }
            if let Some(text) = self.kv_cache_line(colors) {
                field("KV cache", &text);
            }
            if detailed {
                self.push_detailed_fields();
            }
        }

        field("Update", &self.update_line(colors));
        field("Web search", &self.search_line(colors));
    }

    /// Print the models that are loaded and ready, the memory each takes,
    /// and the command that stops them.
    fn print_models(&self, colors: &ColorScheme) {
        if !self.is_running() {
            return;
        }
        let Some(key) = self.model else {
            return;
        };

        let npu_only = self.container_status.contains("NPU-only");
        let memory = container_memory(key.container_name());

        let mut rows: Vec<Vec<Cell>> = Vec::new();
        if !npu_only {
            let stop = if self.npu_sidecars.is_empty() {
                "xenon start"
            } else {
                "xenon npu serve"
            };
            rows.push(vec![
                Cell::new(key.label().to_string()),
                Cell::new("ready · answers").fg(Color::Green),
                memory_cell(memory.engine),
                Cell::new(stop),
            ]);
        }
        for id in &self.npu_sidecars {
            rows.push(vec![
                Cell::new(id.clone()),
                Cell::new("served").fg(Color::Green),
                size_cell(crate::registry::npu::model_size_gib(id)),
                Cell::new(format!("xenon npu stop {id}")),
            ]);
        }
        if rows.is_empty() {
            return;
        }

        let mut table = Table::new();
        table
            .load_style(presets::UTF8_FULL_CONDENSED)
            .set_content_arrangement(ContentArrangement::Dynamic);
        table.set_header(vec![
            Cell::new("Model"),
            Cell::new("State"),
            Cell::new("Memory"),
            Cell::new("Stop"),
        ]);
        for row in rows {
            table.add_row(row);
        }
        println!(
            "\n{}\n{table}",
            colors.colorize("bold", "Models — loaded and ready")
        );
    }

    /// The state of the server itself, with its status symbol.
    ///
    /// The server is the engine: installed and configured, it is ready even
    /// when nothing serves yet — a model that is not loaded is not a server
    /// that is gone.
    fn server_state(&self, colors: &ColorScheme) -> String {
        if self.version.is_none() && !self.is_running() {
            return colors.colorize("yellow", "▲ not installed — run `xenon init`");
        }
        if self.is_running() {
            return format!(
                "{} {}",
                colors.colorize("green", "●"),
                self.container_status
            );
        }
        colors.colorize("dim", "ready · idle")
    }

    /// The engine version and the port it answers on.
    fn version_line(&self, colors: &ColorScheme) -> String {
        let version = self
            .version
            .as_deref()
            .map_or_else(String::new, |version| format!("v{version} · "));
        let text = format!("{version}port {}", self.port);
        if self.is_running() {
            colors.colorize("green", &text)
        } else {
            colors.colorize("dim", &text)
        }
    }

    /// The context the engine was started with.
    fn context_line(&self) -> Option<String> {
        let ctx = self.context?;
        let vision = self.vision.map_or_else(String::new, |on| {
            format!(" · vision {}", if on { "on" } else { "off" })
        });
        Some(format!("{} tokens{vision}", fmt_num(ctx)))
    }

    /// The chats the engine serves right now, with the state symbol.
    fn chats_line(&self, colors: &ColorScheme) -> Option<String> {
        let slots = self.slots?;
        let in_flight = self.in_flight.unwrap_or(0);
        let queued = self.queued.unwrap_or(0);
        let waiting = if queued > 0 {
            format!(" · {queued} waiting")
        } else {
            String::new()
        };
        let text = format!("{in_flight} of {slots} in use{waiting}");
        Some(if in_flight > 0 || queued > 0 {
            format!("{} {text}", colors.colorize("yellow", "▲"))
        } else {
            format!("{} {text}", colors.colorize("green", "●"))
        })
    }

    /// The decode speed the engine reports since its start.
    fn decode_line(&self, colors: &ColorScheme) -> Option<String> {
        let tok_s = self.decode_tok_s?;
        Some(format!(
            "{} {tok_s:.1} tok/s average",
            colors.colorize("green", "●")
        ))
    }

    /// The prompt and generated counters with the prefill speed.
    fn served_line(&self, colors: &ColorScheme) -> Option<String> {
        let (prompt_tok_s, prompt_total, gen_total) = (
            self.prompt_tok_s?,
            self.prompt_tokens_total?,
            self.generated_tokens_total?
        );
        Some(format!(
            "{} {} prompt at {:.0} tok/s · {} generated",
            colors.colorize("green", "●"),
            fmt_count(prompt_total),
            prompt_tok_s,
            fmt_count(gen_total)
        ))
    }

    /// The KV cache fill level, with the state symbol and the 70/90 colors.
    fn kv_cache_line(&self, colors: &ColorScheme) -> Option<String> {
        let kv_type = self.kv_cache_type.as_deref()?;
        let pool = self.kv_pool_positions?;
        let Some(used) = self.kv_used_positions else {
            let text = format!("{kv_type} · pool {} positions", fmt_num(pool));
            return Some(format!("{} {text}", colors.colorize("green", "●")));
        };
        let percent = self.kv_percent().unwrap_or(0);
        let text = format!(
            "{} · {} of {} positions ({percent}%)",
            kv_type,
            fmt_num(used),
            fmt_num(pool)
        );
        Some(match percent {
            0..=69 => format!("{} {text}", colors.colorize("green", "●")),
            70..=89 => format!("{} {text}", colors.colorize("yellow", "▲")),
            _ => format!("{} {text}", colors.colorize("red", "▲"))
        })
    }

    /// The counters the short report leaves out.
    fn push_detailed_fields(&self) {
        if let Some(total) = self.prompt_tokens_total {
            field("Prompt", &format!("{} tokens", fmt_count(total)));
        }
        if let Some(total) = self.generated_tokens_total {
            field("Generated", &format!("{} tokens", fmt_count(total)));
        }
        if !self.npu_sidecars.is_empty() {
            field("NPU sidecars", &self.npu_sidecars.join(", "));
        }
        if let Some(freshness) = &self.weights_freshness {
            field("Weights", freshness);
        }
    }

    /// The state of the engine image against the upstream registry, with the
    /// time of the last check.
    fn update_line(&self, colors: &ColorScheme) -> String {
        let checked = update_checked_text();
        self.update_hint.as_ref().map_or_else(
            || format!("{} up to date · {checked}", colors.colorize("green", "●")),
            |hint| format!("{} {hint} · {checked}", colors.colorize("yellow", "▲"))
        )
    }

    /// The state of the local web search service, with the state symbol.
    fn search_line(&self, colors: &ColorScheme) -> String {
        match self.search_status {
            SearchStatus::Running => format!(
                "{} on — the local service answers",
                colors.colorize("green", "●")
            ),
            SearchStatus::Stopped => format!(
                "{} off — stopped. Start it: xenon search start",
                colors.colorize("yellow", "▲")
            ),
            SearchStatus::NotSetup => format!(
                "{} off — not set up: xenon search install",
                colors.colorize("yellow", "▲")
            )
        }
    }

    /// The line that tells the user what to do next.
    fn print_next_step(&self) {
        println!();
        if !self.is_running() {
            if crate::server::setup_running() {
                println!("The setup runs right now. Watch it: `xenon status`");
                return;
            }
            if !config_exists() {
                println!(
                    "This machine is not set up yet. Run `xenon init` to fetch the server and {}.",
                    ModelKey::Qwen.label()
                );
                return;
            }
            match self.last_used {
                Some(last) => crate::cli::output::hint(&format!(
                    "Next: load the last-used model — `xenon model use {last}` · \
                     the report — `xenon model status`, the table — `xenon model list`"
                )),
                None => crate::cli::output::hint(
                    "Next: load a model — `xenon model use <model>` · \
                     the report — `xenon model status`, the table — `xenon model list`"
                )
            }
            return;
        }
        if self.container_status.contains("NPU-only") {
            crate::cli::output::hint("Next: load the big model — `xenon model use <model>`");
            return;
        }
        if self.model.is_none() {
            crate::cli::output::hint("Next: load a model — `xenon model use <model>`");
            crate::cli::output::hint("Or serve the NPU models alone — `xenon npu serve`");
        }
    }
}

/// Collect the warnings the status carries: the outdated binary, the engine
/// update, the nearly full KV cache, and the requirements the machine
/// misses.
///
/// The human report prints them at the top with the fixes; the JSON report
/// carries them as the `warnings` array with the same codes.
///
/// # Arguments
///
/// * `status` — the server status the warnings come from.
/// * `check` — the machine check the unmet requirements come from.
#[must_use]
pub fn collect_warnings(status: &StatusOutput, check: &MachineCheck) -> Vec<Warning> {
    let mut warnings = Vec::new();

    if let Some(reason) = crate::dev::install::staleness() {
        warnings.push(Warning::new(
            WarningCode::BinaryOutdated,
            format!("The CLI binary is outdated — {reason}"),
            Some("xenon dev install".to_string())
        ));
    }
    if let Some(hint) = &status.update_hint {
        warnings.push(Warning::new(
            WarningCode::EngineUpdateAvailable,
            hint.clone(),
            Some("xenon upgrade --engine".to_string())
        ));
    }
    if let Some(percent) = status.kv_percent()
        && percent >= 90
    {
        warnings.push(Warning::new(
            WarningCode::KvCacheHigh,
            format!("The KV cache is {percent}% full — restart the model to clear it: `xenon model restart`"),
            Some("xenon model restart".to_string())
        ));
    }
    for requirement in &check.requirements {
        if requirement.state != State::Met {
            warnings.push(Warning::new(
                WarningCode::RequirementUnmet,
                format!("{} — {}", requirement.name, requirement.found),
                requirement.fix.clone()
            ));
        }
    }

    warnings
}

/// Build the JSON status report from the machine and the server.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
pub async fn build_status_report(config: &Config) -> AppResult<StatusReport> {
    let (machine, check) = crate::system::report::detect_and_check(config.models_dir.as_deref());
    let status = server_status(config).await?;
    let warnings = collect_warnings(&status, &check);

    Ok(StatusReport {
        schema_version: SCHEMA_VERSION,
        cli: CliReport {
            version:      env!("CARGO_PKG_VERSION"),
            install_path: crate::dev::install::installed_path().display().to_string(),
            up_to_date:   crate::dev::install::staleness().is_none()
        },
        machine: MachineReport::new(&machine, &check),
        server: status.to_server_report(),
        models: model_reports(&status),
        warnings
    })
}

/// The JSON report of the status: the CLI, the machine, the server, the
/// loaded models, and the warnings.
#[derive(Debug, Serialize)]
pub struct StatusReport {
    /// The version of the JSON contract, for the scripts that read it.
    schema_version: u32,
    /// The CLI itself: its version and its install.
    cli:            CliReport,
    /// The machine and the requirements it meets.
    machine:        MachineReport,
    /// The server, its engine, and its counters.
    server:         ServerReport,
    /// The models loaded and ready.
    models:         Vec<ModelReport>,
    /// The warnings, each with its code and its fix.
    warnings:       Vec<Warning>
}

/// The CLI section of the report.
#[derive(Debug, Serialize)]
struct CliReport {
    /// The version of the CLI binary.
    version:      &'static str,
    /// Where the CLI binary lives.
    install_path: String,
    /// Whether the binary is up to date with the source.
    up_to_date:   bool
}

/// The machine section of the report, in raw bytes and stable keys.
#[derive(Debug, Serialize)]
struct MachineReport {
    /// The processor model.
    cpu_model:              String,
    /// The processor thread count.
    cpu_threads:            usize,
    /// The total memory, in bytes.
    memory_total_bytes:     u64,
    /// The memory free right now, in bytes.
    memory_available_bytes: u64,
    /// The graphics card name, when one was found.
    gpu_name:               Option<String>,
    /// The graphics driver, when one was found.
    gpu_driver:             Option<String>,
    /// The graphics memory, in bytes.
    gpu_vram_total_bytes:   Option<u64>,
    /// The unified graphics memory, in bytes.
    gpu_gtt_total_bytes:    Option<u64>,
    /// The accelerator device, when one was found.
    npu_device:             Option<String>,
    /// The accelerator driver, when one was found.
    npu_driver:             Option<String>,
    /// The free disk space, in bytes.
    disk_free_bytes:        Option<u64>,
    /// The total disk space, in bytes.
    disk_total_bytes:       Option<u64>,
    /// The kernel release.
    kernel_release:         String,
    /// The container runtime, when one was found.
    runtime:                Option<String>,
    /// Every requirement, with the state the machine meets it in.
    requirements:           Vec<RequirementReport>
}

/// One machine requirement in the report.
#[derive(Debug, Serialize)]
struct RequirementReport {
    /// What the requirement is.
    name:  &'static str,
    /// The state: `met`, `warning`, or `missing`.
    state: &'static str,
    /// What to do when the requirement is not met.
    fix:   Option<String>
}

/// The server section of the report.
#[derive(Debug, Serialize)]
struct ServerReport {
    /// Whether the server container runs.
    running:                bool,
    /// The container status text, when it runs.
    container_status:       Option<String>,
    /// The engine version.
    version:                Option<String>,
    /// The port the server answers on.
    port:                   u16,
    /// The last model the server served.
    last_used_model:        Option<String>,
    /// The context the engine started with, in tokens.
    context_tokens:         Option<u64>,
    /// Whether vision is enabled.
    vision:                 Option<bool>,
    /// The chat slots the engine serves.
    slots:                  Option<u32>,
    /// The requests in flight.
    in_flight:              Option<u32>,
    /// The requests queued.
    queued:                 Option<u32>,
    /// The decode speed, in tokens per second.
    decode_tok_s:           Option<f64>,
    /// The prefill speed, in tokens per second.
    prompt_tok_s:           Option<f64>,
    /// The prompt tokens served since the start.
    prompt_tokens_total:    Option<f64>,
    /// The tokens generated since the start.
    generated_tokens_total: Option<f64>,
    /// The requests the engine completed since its start.
    requests_total:         Option<u64>,
    /// How long the oldest request in flight has been running, in seconds.
    busy_for_seconds:       Option<f64>,
    /// The speculative drafter the engine uses, such as `mtp`.
    drafter:                Option<String>,
    /// The draft tokens the drafter proposed since its start.
    draft_tokens_total:     Option<f64>,
    /// The draft tokens the engine accepted since its start.
    draft_accepted_total:   Option<f64>,
    /// The KV pool compaction events since the engine start.
    compact_total:          Option<u64>,
    /// The KV cache dtype.
    kv_cache_type:          Option<String>,
    /// The KV cache pool, in positions.
    kv_pool_positions:      Option<u64>,
    /// The KV cache positions in use.
    kv_used_positions:      Option<u64>,
    /// The engine image against the upstream registry.
    update:                 UpdateReport,
    /// The web search service: `running`, `stopped`, or `not_setup`.
    search:                 &'static str
}

/// The update section of the report.
#[derive(Debug, Serialize)]
struct UpdateReport {
    /// Whether the engine image is up to date.
    up_to_date:          bool,
    /// The verdict of the update check, when an update exists.
    hint:                Option<String>,
    /// The age of the last registry check, in minutes.
    checked_minutes_ago: Option<u64>
}

/// One loaded model in the report.
#[derive(Debug, Serialize)]
struct ModelReport {
    /// The machine-readable id of the model.
    id:           String,
    /// The name the terminal shows.
    label:        String,
    /// The state: `ready` for the big model, `served` for a sidecar.
    state:        &'static str,
    /// The memory the model takes, in bytes.
    memory_bytes: Option<u64>,
    /// The command that stops the model.
    stop_command: String
}

impl MachineReport {
    /// Build the machine section from the facts and the check.
    fn new(info: &MachineInfo, check: &MachineCheck) -> Self {
        Self {
            cpu_model:              info.cpu.model.clone(),
            cpu_threads:            info.cpu.threads,
            memory_total_bytes:     info.memory.total,
            memory_available_bytes: info.memory.available,
            gpu_name:               info.gpu.as_ref().map(|gpu| gpu.name.clone()),
            gpu_driver:             info.gpu.as_ref().map(|gpu| gpu.driver.clone()),
            gpu_vram_total_bytes:   info.gpu.as_ref().map(|gpu| gpu.vram_total),
            gpu_gtt_total_bytes:    info.gpu.as_ref().map(|gpu| gpu.gtt_total),
            npu_device:             info.npu.as_ref().map(|npu| npu.device.clone()),
            npu_driver:             info.npu.as_ref().map(|npu| npu.driver.clone()),
            disk_free_bytes:        info.disk.as_ref().map(|disk| disk.free),
            disk_total_bytes:       info.disk.as_ref().map(|disk| disk.total),
            kernel_release:         info.kernel.release.clone(),
            runtime:                info.runtime.as_ref().map(|runtime| runtime.name.clone()),
            requirements:           check
                .requirements
                .iter()
                .map(RequirementReport::new)
                .collect()
        }
    }
}

impl RequirementReport {
    /// Build one requirement row from the checked requirement.
    fn new(requirement: &Requirement) -> Self {
        let state = match requirement.state {
            State::Met => "met",
            State::Missing => "missing",
            State::Warning => "warning"
        };
        Self {
            name: requirement.name,
            state,
            fix: requirement.fix.clone()
        }
    }
}

impl StatusOutput {
    /// The server section of the report.
    fn to_server_report(&self) -> ServerReport {
        ServerReport {
            running:                self.is_running(),
            container_status:       (!self.container_status.is_empty())
                .then(|| self.container_status.clone()),
            version:                self.version.clone(),
            port:                   self.port,
            last_used_model:        self.last_used.map(|key| key.to_string()),
            context_tokens:         self.context,
            vision:                 self.vision,
            slots:                  self.slots,
            in_flight:              self.in_flight,
            queued:                 self.queued,
            decode_tok_s:           self.decode_tok_s,
            prompt_tok_s:           self.prompt_tok_s,
            prompt_tokens_total:    self.prompt_tokens_total,
            generated_tokens_total: self.generated_tokens_total,
            requests_total:         self.requests_total,
            busy_for_seconds:       self.busy_for_s,
            drafter:                self.drafter.clone(),
            draft_tokens_total:     self.draft_tokens_total,
            draft_accepted_total:   self.draft_accepted_total,
            compact_total:          self.compact_total,
            kv_cache_type:          self.kv_cache_type.clone(),
            kv_pool_positions:      self.kv_pool_positions,
            kv_used_positions:      self.kv_used_positions,
            update:                 UpdateReport {
                up_to_date:          self.update_hint.is_none(),
                hint:                self.update_hint.clone(),
                checked_minutes_ago: update_checked_minutes()
            },
            search:                 match self.search_status {
                SearchStatus::Running => "running",
                SearchStatus::Stopped => "stopped",
                SearchStatus::NotSetup => "not_setup"
            }
        }
    }

    /// The KV cache fill level in percent, when both numbers are known.
    fn kv_percent(&self) -> Option<u64> {
        let used = self.kv_used_positions?;
        let pool = self.kv_pool_positions?;
        Some(used.saturating_mul(100).checked_div(pool).unwrap_or(0))
    }
}

/// The loaded models of the report, with the memory and the stop command.
fn model_reports(status: &StatusOutput) -> Vec<ModelReport> {
    let mut reports = Vec::new();
    if !status.is_running() {
        return reports;
    }
    let Some(key) = status.model else {
        return reports;
    };

    let npu_only = status.container_status.contains("NPU-only");
    let memory = container_memory(key.container_name());

    if !npu_only {
        let stop = if status.npu_sidecars.is_empty() {
            "xenon start"
        } else {
            "xenon npu serve"
        };
        reports.push(ModelReport {
            id:           key.to_string(),
            label:        key.label().to_string(),
            state:        "ready",
            memory_bytes: memory.engine.map(|kib| kib.saturating_mul(1024)),
            stop_command: stop.to_string()
        });
    }
    for id in &status.npu_sidecars {
        reports.push(ModelReport {
            id:           id.clone(),
            label:        id.clone(),
            state:        "served",
            memory_bytes: crate::registry::npu::model_size_bytes(id),
            stop_command: format!("xenon npu stop {id}")
        });
    }

    reports
}

/// Whether the machine carries a configuration.
///
/// The configuration lives in the machine-level file; a checkout may keep its
/// own `config.env` beside it.
fn config_exists() -> bool {
    std::path::Path::new("config.env").is_file() || crate::config::config_fallback_path().is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_top_lines_split_into_engine_and_npu() {
        let memory = parse_container_top(
            "32998364 flash_serve-qwe\n16606956 halogen-npu\n490348 python3\n"
        );
        assert_eq!(memory.engine, Some(32_998_364));
        assert_eq!(memory.npu, Some(16_606_956));
    }

    #[test]
    fn a_missing_service_stays_a_dash() {
        let memory = parse_container_top("32998364 flash_serve-qwe\n");
        assert_eq!(memory.engine, Some(32_998_364));
        assert_eq!(memory.npu, None);
    }

    #[test]
    fn a_container_that_vanished_is_not_running() {
        let mut output = StatusOutput::idle(8731);
        output.container_status = String::new();
        assert!(!output.is_running());
        output.container_status = "not running".to_string();
        assert!(!output.is_running());
        output.container_status = "Up 3 hours".to_string();
        assert!(output.is_running());
    }

    #[test]
    fn one_hour_and_one_day_stay_singular() {
        assert_eq!(checked_ago(0), "checked just now");
        assert_eq!(checked_ago(1), "checked 1 minute ago");
        assert_eq!(checked_ago(59), "checked 59 minutes ago");
        assert_eq!(checked_ago(60), "checked 1 hour ago");
        assert_eq!(checked_ago(119), "checked 1 hour ago");
        assert_eq!(checked_ago(120), "checked 2 hours ago");
        assert_eq!(checked_ago(1439), "checked 23 hours ago");
        assert_eq!(checked_ago(1440), "checked 1 day ago");
        assert_eq!(checked_ago(2879), "checked 1 day ago");
        assert_eq!(checked_ago(2880), "checked 2 days ago");
    }

    #[test]
    fn test_search_status_enum() {
        assert_eq!(SearchStatus::Running, SearchStatus::Running);
        assert_ne!(SearchStatus::Running, SearchStatus::Stopped);
    }
}
