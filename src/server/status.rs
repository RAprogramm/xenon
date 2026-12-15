// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Status — the CLI itself, the machine, the server, and the loaded models
//! with the memory each takes.

use std::{collections::HashMap, process::Command};

use comfy_table::{Cell, Color, ContentArrangement, Table, presets};

use crate::{
    cli::output::ColorScheme,
    config::Config,
    error::{AppError, AppResult},
    podman::container_env,
    registry::models::ModelKey,
    server::{
        HFS_SEARCH_CONTAINER, container_running, last_used_model, running_model_key,
        server_without_checkpoint
    },
    weights::freshness_for
};

fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut result = String::new();
    let chars: Vec<char> = s.chars().rev().collect();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && i % 3 == 0 {
            result.push(',');
        }
        result.push(*c);
    }
    result.chars().rev().collect()
}

/// Status output structure.
#[derive(Debug, Clone)]
pub struct StatusOutput {
    pub model:                  Option<ModelKey>,
    pub container_status:       String,
    pub version:                Option<String>,
    pub port:                   u16,
    pub last_used:              Option<ModelKey>,
    pub context:                Option<u64>,
    pub vision:                 Option<bool>,
    pub slots:                  Option<u32>,
    pub in_flight:              Option<u32>,
    pub queued:                 Option<u32>,
    pub decode_tok_s:           Option<f64>,
    pub prompt_tok_s:           Option<f64>,
    pub prompt_tokens_total:    Option<u64>,
    pub generated_tokens_total: Option<u64>,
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
            vision: None,
            slots: None,
            in_flight: None,
            queued: None,
            decode_tok_s: None,
            prompt_tok_s: None,
            prompt_tokens_total: None,
            generated_tokens_total: None,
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
    output.vision = health.vision;
    output.slots = health.slots;
    output.in_flight = health.in_flight;
    output.queued = health.queued;
    output.decode_tok_s = metrics.decode_tok_s;
    output.prompt_tok_s = metrics.prompt_tok_s;
    output.prompt_tokens_total = metrics.prompt_tokens_total;
    output.generated_tokens_total = metrics.generated_tokens_total;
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
        kv_cache_type:     json
            .get("kv_cache")
            .and_then(|v| v.as_str())
            .map(String::from),
        kv_pool_positions: json
            .get("kv_pool_positions")
            .and_then(serde_json::Value::as_u64)
    })
}

#[derive(Debug)]
struct MetricsResponse {
    decode_tok_s:           Option<f64>,
    prompt_tok_s:           Option<f64>,
    prompt_tokens_total:    Option<u64>,
    generated_tokens_total: Option<u64>,
    kv_used_positions:      Option<u64>
}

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
            kv_used_positions:      None
        });
    }

    let text = response.text().await?;
    let mut metrics = HashMap::new();

    for line in text.lines() {
        if line.starts_with("llamacpp:") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                metrics.insert(parts[0].to_string(), parts[1].to_string());
            }
        }
    }

    let gt = metrics
        .get("llamacpp:tokens_predicted_total")
        .and_then(|s| s.parse::<u64>().ok());
    let gt_rate = metrics
        .get("llamacpp:tokens_predicted_total")
        .and_then(|s| s.parse::<f64>().ok());
    let gs = metrics
        .get("llamacpp:tokens_predicted_seconds_total")
        .and_then(|s| s.parse::<f64>().ok());
    let pt = metrics
        .get("llamacpp:prompt_tokens_total")
        .and_then(|s| s.parse::<u64>().ok());
    let pt_rate = metrics
        .get("llamacpp:prompt_tokens_total")
        .and_then(|s| s.parse::<f64>().ok());
    let ps = metrics
        .get("llamacpp:prompt_seconds_total")
        .and_then(|s| s.parse::<f64>().ok());
    let kv_used = metrics
        .get("llamacpp:kv_cache_tokens")
        .and_then(|s| s.parse().ok());

    Ok(MetricsResponse {
        decode_tok_s:           gt_rate
            .zip(gs)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        prompt_tok_s:           pt_rate
            .zip(ps)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        prompt_tokens_total:    pt,
        generated_tokens_total: gt,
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

/// Print the section about the CLI itself: the version and the install.
pub fn print_cli(colors: &ColorScheme) {
    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED)
        .set_content_arrangement(ContentArrangement::Dynamic);
    table.add_row(vec![
        Cell::new("Version"),
        Cell::new(env!("CARGO_PKG_VERSION")).fg(Color::Green),
    ]);

    let install = crate::dev::install::installed_path().display().to_string();
    table.add_row(vec![
        Cell::new("Install"),
        crate::dev::install::staleness().map_or_else(
            || Cell::new(format!("{install} · up to date")).fg(Color::Green),
            |reason| Cell::new(format!("{install} · {reason}")).fg(Color::Yellow)
        ),
    ]);
    println!("{}\n{table}", colors.colorize("bold", "hfs — the CLI"));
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

    /// Print the server report as one table.
    fn print_table(&self, colors: &ColorScheme, detailed: bool) {
        println!("{}", colors.colorize("bold", "Server"));

        let mut table = Table::new();
        table
            .load_style(presets::UTF8_FULL_CONDENSED)
            .set_content_arrangement(ContentArrangement::Dynamic);

        let running = self.is_running();
        table.add_row(vec![Cell::new("Server"), self.server_cell(running)]);
        table.add_row(vec![Cell::new("Version"), self.version_cell()]);

        if running {
            self.push_context_row(&mut table);
            self.push_chats_row(&mut table);
            self.push_rates_rows(&mut table);
            self.push_kv_cache_row(&mut table);
            if detailed {
                self.push_detailed_rows(&mut table);
            }
        }

        table.add_row(vec![Cell::new("Update"), self.update_cell()]);
        table.add_row(vec![Cell::new("Web search"), self.search_cell()]);

        println!("{table}");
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
                "hfs start"
            } else {
                "hfs npu serve"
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
                Cell::new(format!("hfs npu stop {id}")),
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

    /// The state of the server itself.
    ///
    /// The server is the engine: installed and configured, it is ready even
    /// when nothing serves yet — a model that is not loaded is not a server
    /// that is gone.
    fn server_cell(&self, running: bool) -> Cell {
        if self.version.is_none() && !running {
            return Cell::new("not installed — run `hfs init`").fg(Color::Yellow);
        }
        if running {
            return Cell::new(&self.container_status).fg(Color::Green);
        }
        Cell::new("ready · idle").fg(Color::DarkGrey)
    }

    /// The engine version and the port it answers on.
    fn version_cell(&self) -> Cell {
        if !self.is_running() {
            let installed = self.version.clone().map(|version| format!("v{version} · "));
            let prefix = installed.unwrap_or_default();
            return Cell::new(format!("{prefix}port {}", self.port)).fg(Color::DarkGrey);
        }
        let version = self
            .version
            .as_deref()
            .map_or_else(String::new, |version| format!("v{version} · "));
        Cell::new(format!("{}port {}", version, self.port)).fg(Color::Green)
    }

    /// The context the engine was started with.
    fn push_context_row(&self, table: &mut Table) {
        let Some(ctx) = self.context else {
            return;
        };
        let vision = self.vision.map_or_else(String::new, |on| {
            format!(" · vision {}", if on { "on" } else { "off" })
        });
        table.add_row(vec![
            Cell::new("Context"),
            Cell::new(format!("{ctx} tokens{vision}")),
        ]);
    }

    /// The chats the engine serves right now.
    fn push_chats_row(&self, table: &mut Table) {
        let Some(slots) = self.slots else {
            return;
        };
        let in_flight = self.in_flight.unwrap_or(0);
        let queued = self.queued.unwrap_or(0);
        let waiting = if queued > 0 {
            format!(" · {queued} waiting")
        } else {
            String::new()
        };
        let text = format!("{in_flight} of {slots} in use{waiting}");
        let cell = if in_flight > 0 || queued > 0 {
            Cell::new(text).fg(Color::Yellow)
        } else {
            Cell::new(text).fg(Color::Green)
        };
        table.add_row(vec![Cell::new("Chats"), cell]);
    }

    /// The speeds the engine reports since its start.
    fn push_rates_rows(&self, table: &mut Table) {
        if let Some(tok_s) = self.decode_tok_s {
            table.add_row(vec![
                Cell::new("Decode"),
                Cell::new(format!("{tok_s:.1} tok/s average")).fg(Color::Green),
            ]);
        }
        if let (Some(prompt_tok_s), Some(prompt_total), Some(gen_total)) = (
            self.prompt_tok_s,
            self.prompt_tokens_total,
            self.generated_tokens_total
        ) {
            let prompt_rate = format!("{prompt_tok_s:.0}");
            table.add_row(vec![
                Cell::new("Served"),
                Cell::new(format!(
                    "{} prompt at {} tok/s · {} generated",
                    fmt_num(prompt_total),
                    prompt_rate,
                    fmt_num(gen_total)
                )),
            ]);
        }
    }

    /// The KV cache fill level.
    fn push_kv_cache_row(&self, table: &mut Table) {
        let (Some(kv_type), Some(pool)) = (&self.kv_cache_type, self.kv_pool_positions) else {
            return;
        };
        let cell = self.kv_used_positions.map_or_else(
            || Cell::new(format!("{kv_type} · pool {} positions", fmt_num(pool))).fg(Color::Green),
            |used| {
                let percent = used.saturating_mul(100).checked_div(pool).unwrap_or(0);
                let text = format!(
                    "{} · {} of {} positions ({percent}%)",
                    kv_type,
                    fmt_num(used),
                    fmt_num(pool)
                );
                if percent < 70 {
                    Cell::new(text).fg(Color::Green)
                } else if percent < 90 {
                    Cell::new(text).fg(Color::Yellow)
                } else {
                    Cell::new(text).fg(Color::Red)
                }
            }
        );
        table.add_row(vec![Cell::new("KV cache"), cell]);
    }

    /// The counters the short report leaves out.
    fn push_detailed_rows(&self, table: &mut Table) {
        if let Some(total) = self.prompt_tokens_total {
            table.add_row(vec![Cell::new("Prompt tokens"), Cell::new(fmt_num(total))]);
        }
        if let Some(total) = self.generated_tokens_total {
            table.add_row(vec![
                Cell::new("Generated tokens"),
                Cell::new(fmt_num(total)),
            ]);
        }
        if !self.npu_sidecars.is_empty() {
            table.add_row(vec![
                Cell::new("NPU sidecars"),
                Cell::new(self.npu_sidecars.join(", ")),
            ]);
        }
        if let Some(freshness) = &self.weights_freshness {
            table.add_row(vec![Cell::new("Weights"), Cell::new(freshness.clone())]);
        }
    }

    /// The state of the engine image against the upstream registry.
    ///
    /// One row: the verdict from the update check plus the time of the last
    /// check. The verdict is green when up to date, yellow otherwise.
    fn update_cell(&self) -> Cell {
        let checked = crate::registry::upstream::load_cache().map_or_else(
            || "never checked".to_string(),
            |cache| {
                let minutes = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |now| now.as_secs().saturating_sub(cache.fetched_at) / 60);
                checked_ago(minutes)
            }
        );

        self.update_hint.as_ref().map_or_else(
            || Cell::new(format!("up to date · {checked}")).fg(Color::Green),
            |hint| Cell::new(format!("{hint} · {checked}")).fg(Color::Yellow)
        )
    }

    /// The state of the local web search service.
    fn search_cell(&self) -> Cell {
        match self.search_status {
            SearchStatus::Running => Cell::new("on — the local service answers").fg(Color::Green),
            SearchStatus::Stopped => {
                Cell::new("off — stopped. Start it: hfs search start").fg(Color::Yellow)
            }
            SearchStatus::NotSetup => {
                Cell::new("off — not set up: hfs search install").fg(Color::Yellow)
            }
        }
    }

    /// The line that tells the user what to do next.
    fn print_next_step(&self) {
        println!();
        if !self.is_running() {
            if crate::server::setup_running() {
                println!("The setup runs right now. Watch it: `hfs status`");
                return;
            }
            if !config_exists() {
                println!(
                    "This machine is not set up yet. Run `hfs init` to fetch the server and {}.",
                    ModelKey::Qwen.label()
                );
                return;
            }
            match self.last_used {
                Some(last) => crate::cli::output::hint(&format!(
                    "Next: load the last-used model — `hfs model use {last}` · \
                     the report — `hfs model status`, the table — `hfs model list`"
                )),
                None => crate::cli::output::hint(
                    "Next: load a model — `hfs model use <model>` · \
                     the report — `hfs model status`, the table — `hfs model list`"
                )
            }
            return;
        }
        if self.container_status.contains("NPU-only") {
            crate::cli::output::hint("Next: load the big model — `hfs model use <model>`");
            return;
        }
        if self.model.is_none() {
            crate::cli::output::hint("Next: load a model — `hfs model use <model>`");
            crate::cli::output::hint("Or serve the NPU models alone — `hfs npu serve`");
        }
    }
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
