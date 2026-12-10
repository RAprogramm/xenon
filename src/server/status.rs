// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Server status — health, metrics, live tok/s, KV cache, NPU sidecars.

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
    weights::weights_fresh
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
    pub model:                    Option<ModelKey>,
    pub container_status:         String,
    pub version:                  Option<String>,
    pub port:                     u16,
    pub last_used:                Option<ModelKey>,
    pub context:                  Option<u64>,
    pub vision:                   Option<bool>,
    pub slots:                    Option<u32>,
    pub in_flight:                Option<u32>,
    pub queued:                   Option<u32>,
    pub decode_tok_s:             Option<f64>,
    pub prompt_tok_s:             Option<f64>,
    pub prompt_tokens_total:      Option<u64>,
    pub generated_tokens_total:   Option<u64>,
    pub kv_cache_type:            Option<String>,
    pub kv_pool_positions:        Option<u64>,
    pub kv_used_positions:        Option<u64>,
    pub npu_sidecars:             Vec<String>,
    pub npu_wanted_but_no_device: bool,
    pub weights_freshness:        Option<String>,
    pub update_hint:              Option<String>,
    pub search_status:            SearchStatus
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchStatus {
    Running,
    Stopped,
    NotSetup
}

/// The status of a server that runs the NPU models alone.
fn npu_only_status(key: ModelKey, status: &str, port: u16, sidecars: Vec<String>) -> StatusOutput {
    StatusOutput {
        model: Some(key),
        container_status: format!("NPU-only ({status})"),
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
        npu_sidecars: sidecars,
        npu_wanted_but_no_device: false,
        weights_freshness: None,
        update_hint: None,
        search_status: search_status()
    }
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

    let npu_wanted = config
        .halogen_npu_models
        .as_ref()
        .is_some_and(|models| !models.is_empty());
    let npu_device = crate::registry::npu::npu_device_for_container(config);
    let npu_wanted_but_no_device = npu_wanted && npu_device.is_none();

    let sidecars = crate::server::served_sidecars(config).await?;
    let models_dir = config.models_dir.clone().unwrap_or_default();

    Ok(StatusOutput {
        model: Some(key),
        container_status: status,
        version,
        port,
        last_used: last_used_model(),
        context: health.context,
        vision: health.vision,
        slots: health.slots,
        in_flight: health.in_flight,
        queued: health.queued,
        decode_tok_s: metrics.decode_tok_s,
        prompt_tok_s: metrics.prompt_tok_s,
        prompt_tokens_total: metrics.prompt_tokens_total,
        generated_tokens_total: metrics.generated_tokens_total,
        kv_cache_type: health.kv_cache_type,
        kv_pool_positions: health.kv_pool_positions,
        kv_used_positions: metrics.kv_used_positions,
        npu_sidecars: sidecars,
        npu_wanted_but_no_device,
        weights_freshness: weights_fresh(
            &models_dir,
            config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false),
            &crate::weights::selected_checkpoint(config)
        )?,
        update_hint: None,
        search_status: search_status()
    })
}

/// The status of a machine where no model runs.
fn stopped_status(port: u16) -> StatusOutput {
    StatusOutput {
        model: None,
        container_status: "not running".to_string(),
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
        npu_wanted_but_no_device: false,
        weights_freshness: None,
        update_hint: None,
        search_status: search_status()
    }
}

/// The status of a server that answers without any model loaded.
fn bare_server_status(port: u16, status: &str) -> StatusOutput {
    StatusOutput {
        model: None,
        container_status: format!("running without a model ({status})"),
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
        npu_wanted_but_no_device: false,
        weights_freshness: None,
        update_hint: None,
        search_status: search_status()
    }
}

/// Get server status.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn server_status(config: &Config) -> AppResult<StatusOutput> {
    let port = config.get::<u16>("PORT", "PORT", 8731);
    let api_key = config.halogen_api_key.clone().unwrap_or_default();

    let Some(key) = running_model_key()? else {
        let mut output = stopped_status(port);
        output.update_hint = image_update_hint(config);
        return Ok(output);
    };

    let container = key.container_name();
    let status = container_status(container)?;

    if server_without_checkpoint(container) {
        let sidecars = crate::server::served_sidecars(config).await?;
        let mut output = if sidecars.is_empty() {
            bare_server_status(port, &status)
        } else {
            npu_only_status(key, &status, port, sidecars)
        };
        output.update_hint = image_update_hint(config);
        return Ok(output);
    }

    let mut output = running_status(config, key, status, port, &api_key).await?;
    output.update_hint = image_update_hint(config);
    Ok(output)
}

/// The image update the upstream registry has over the configured image.
///
/// The check reads the local registry cache only: a status never waits on the
/// network. `hfs refresh` refreshes the cache and the image.
fn image_update_hint(config: &Config) -> Option<String> {
    if !crate::registry::upstream::cache_is_fresh() {
        return Some("unknown — run `hfs refresh` to check".to_string());
    }

    let image = config.halogen_image.as_deref()?;
    let current = crate::config::images::image_version_local(image)
        .ok()
        .or_else(|| crate::config::images::image_version(image).ok())?;
    let latest = crate::registry::upstream::current().latest_stable_version()?;

    (crate::config::images::version_compare(&latest, &current) > 0)
        .then(|| format!("{latest} available — run `hfs refresh` to update"))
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
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;

    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }

    let response = req.send().await?;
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
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;

    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }

    let response = req.send().await?;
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
impl StatusOutput {
    /// Print the report.
    ///
    /// # Arguments
    ///
    /// * `colors` — the colour scheme the terminal uses.
    pub fn print(&self, _colors: &ColorScheme) {
        self.print_table();
    }

    /// Whether the server container runs at all.
    fn is_running(&self) -> bool {
        !self.container_status.starts_with("not running")
    }

    /// Print the server report as one table.
    fn print_table(&self) {
        let mut table = Table::new();
        table
            .load_style(presets::UTF8_FULL_CONDENSED)
            .set_content_arrangement(ContentArrangement::Dynamic);

        let running = self.is_running();
        table.add_row(vec![
            Cell::new("Server"),
            if running {
                Cell::new(&self.container_status).fg(Color::Green)
            } else {
                Cell::new("not running").fg(Color::Yellow)
            },
        ]);
        table.add_row(vec![Cell::new("Model"), self.model_cell()]);
        table.add_row(vec![Cell::new("Version"), self.version_cell()]);

        if running && self.model.is_some() && !self.container_status.contains("NPU-only") {
            self.push_context_row(&mut table);
            self.push_chats_row(&mut table);
            self.push_rates_rows(&mut table);
            self.push_kv_cache_row(&mut table);
        }

        table.add_row(vec![Cell::new("NPU models"), self.npu_cell()]);
        table.add_row(vec![Cell::new("Model files"), self.weights_cell()]);
        table.add_row(vec![Cell::new("Update"), self.update_cell()]);
        table.add_row(vec![Cell::new("Web search"), self.search_cell()]);

        println!("{table}");
        self.print_next_step();
    }

    /// The state of the model the server serves.
    fn model_cell(&self) -> Cell {
        if let Some(model) = self.model {
            if self.container_status.contains("NPU-only") {
                return Cell::new("the NPU sidecars alone").fg(Color::Yellow);
            }
            return Cell::new(format!("{model} — {}", model.label())).fg(Color::Green);
        }
        if self.is_running() {
            return Cell::new("none loaded").fg(Color::Yellow);
        }
        let text = self.last_used.map_or_else(
            || "none — nothing chosen yet".to_string(),
            |last| format!("none — last used: {last}")
        );
        Cell::new(text).fg(Color::DarkGrey)
    }

    /// The engine version and the port it answers on.
    fn version_cell(&self) -> Cell {
        if !self.is_running() {
            return Cell::new(format!("port {}", self.port)).fg(Color::DarkGrey);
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

    /// The state of the NPU sidecar models.
    fn npu_cell(&self) -> Cell {
        if self.npu_wanted_but_no_device {
            return Cell::new("named in the configuration, the machine has no device yet")
                .fg(Color::Yellow);
        }
        if self.npu_sidecars.is_empty() {
            return Cell::new("none").fg(Color::DarkGrey);
        }
        Cell::new(self.npu_sidecars.join(", ")).fg(Color::Green)
    }

    /// The state of the downloaded model files.
    fn weights_cell(&self) -> Cell {
        match self.weights_freshness.as_deref() {
            Some("current") => {
                Cell::new("current — the same as the listing on Hugging Face").fg(Color::Green)
            }
            Some("changed") => Cell::new(
                "the listing on Hugging Face changed — run `hfs upgrade --models` to repair"
            )
            .fg(Color::Yellow),
            _ => Cell::new("—").fg(Color::DarkGrey)
        }
    }

    /// The state of the engine image against the upstream registry.
    fn update_cell(&self) -> Cell {
        self.update_hint.as_ref().map_or_else(
            || Cell::new("up to date").fg(Color::Green),
            |hint| Cell::new(hint.clone()).fg(Color::Yellow)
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
                Some(last) => println!(
                    "Start the last-used model: `hfs model use` (or `hfs model use {last}`)"
                ),
                None => {
                    println!(
                        "Choose a model: `hfs model list`, start one: `hfs model use <model>`"
                    );
                }
            }
            return;
        }
        if self.container_status.contains("NPU-only") {
            println!("Start the big model: `hfs model use`");
            return;
        }
        if self.model.is_none() {
            println!("Load a model: `hfs model use <model>`");
            println!("Serve the NPU models alone: `hfs npu serve`");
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
    fn test_search_status_enum() {
        assert_eq!(SearchStatus::Running, SearchStatus::Running);
        assert_ne!(SearchStatus::Running, SearchStatus::Stopped);
    }
}
