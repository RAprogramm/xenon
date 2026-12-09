// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Server status — health, metrics, live tok/s, KV cache, NPU sidecars.

use crate::cli::output::{ColorScheme, LABEL_WIDTH};
use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::podman::container_env;
use crate::registry::models::ModelKey;
use crate::server::{
    HFS_SEARCH_CONTAINER, container_running, last_used_model, running_model_key,
    server_without_checkpoint,
};
use crate::weights::weights_fresh;
use std::collections::HashMap;
use std::process::Command;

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
    pub model: Option<ModelKey>,
    pub container_status: String,
    pub version: Option<String>,
    pub port: u16,
    pub last_used: Option<ModelKey>,
    pub context: Option<u64>,
    pub vision: Option<bool>,
    pub slots: Option<u32>,
    pub in_flight: Option<u32>,
    pub queued: Option<u32>,
    pub decode_tok_s: Option<f64>,
    pub prompt_tok_s: Option<f64>,
    pub prompt_tokens_total: Option<u64>,
    pub generated_tokens_total: Option<u64>,
    pub kv_cache_type: Option<String>,
    pub kv_pool_positions: Option<u64>,
    pub kv_used_positions: Option<u64>,
    pub npu_sidecars: Vec<String>,
    pub npu_wanted_but_no_device: bool,
    pub weights_freshness: Option<String>,
    pub update_hint: Option<String>,
    pub search_status: SearchStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchStatus {
    Running,
    Stopped,
    NotSetup,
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
        search_status: search_status(),
    }
}

/// The status of a server that runs the full model.
async fn running_status(
    config: &Config,
    key: ModelKey,
    status: String,
    port: u16,
    api_key: &str,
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

    let sidecars = served_sidecars(port, api_key).await?;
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
            &crate::weights::selected_checkpoint(config),
        )?,
        update_hint: None,
        search_status: search_status(),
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
        search_status: search_status(),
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
        return Ok(stopped_status(port));
    };

    let container = key.container_name();
    let status = container_status(container)?;

    if server_without_checkpoint(container) {
        let sidecars = served_sidecars(port, &api_key).await?;
        return Ok(npu_only_status(key, &status, port, sidecars));
    }

    running_status(config, key, status, port, &api_key).await
}

fn container_status(name: &str) -> AppResult<String> {
    let output = Command::new("podman")
        .args([
            "ps",
            "--format",
            "{{.Status}}",
            "--filter",
            &format!("name=^{name}$"),
        ])
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[derive(Debug)]
struct HealthResponse {
    context: Option<u64>,
    vision: Option<bool>,
    slots: Option<u32>,
    in_flight: Option<u32>,
    queued: Option<u32>,
    kv_cache_type: Option<String>,
    kv_pool_positions: Option<u64>,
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
            message: format!("Health check failed: {}", response.status()),
        });
    }

    let json: serde_json::Value = response.json().await?;

    Ok(HealthResponse {
        context: json.get("context").and_then(serde_json::Value::as_u64),
        vision: json
            .get("vision")
            .and_then(|v| v.get("enabled"))
            .and_then(serde_json::Value::as_bool),
        slots: json
            .get("slots")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        in_flight: json
            .get("in_flight")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        queued: json
            .get("queued")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        kv_cache_type: json
            .get("kv_cache")
            .and_then(|v| v.as_str())
            .map(String::from),
        kv_pool_positions: json
            .get("kv_pool_positions")
            .and_then(serde_json::Value::as_u64),
    })
}

#[derive(Debug)]
struct MetricsResponse {
    decode_tok_s: Option<f64>,
    prompt_tok_s: Option<f64>,
    prompt_tokens_total: Option<u64>,
    generated_tokens_total: Option<u64>,
    kv_used_positions: Option<u64>,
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
            decode_tok_s: None,
            prompt_tok_s: None,
            prompt_tokens_total: None,
            generated_tokens_total: None,
            kv_used_positions: None,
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
        decode_tok_s: gt_rate
            .zip(gs)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        prompt_tok_s: pt_rate
            .zip(ps)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        prompt_tokens_total: pt,
        generated_tokens_total: gt,
        kv_used_positions: kv_used,
    })
}

async fn served_sidecars(port: u16, api_key: &str) -> AppResult<Vec<String>> {
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;

    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }

    let response = req.send().await?;
    if !response.status().is_success() {
        return Ok(Vec::new());
    }

    let json: serde_json::Value = response.json().await?;

    let health_url = format!("http://127.0.0.1:{port}/health");
    let mut health_req = client.get(&health_url);
    if !api_key.is_empty() {
        health_req = health_req.header("Authorization", format!("Bearer {api_key}"));
    }
    let health_json = match health_req.send().await {
        Ok(response) => response.json::<serde_json::Value>().await.ok(),
        Err(_) => None,
    };
    let main_model = health_json
        .as_ref()
        .and_then(|j| j.get("model"))
        .and_then(|v| v.as_str())
        .map(String::from);

    let mut sidecars = Vec::new();
    if let Some(data) = json.get("data").and_then(|v| v.as_array()) {
        for model in data {
            if let Some(id) = model.get("id").and_then(|v| v.as_str())
                && (main_model.as_deref() != Some(id)
                    || crate::registry::npu::npu_models(&Config::default())
                        .is_some_and(|s| s.contains(id)))
            {
                sidecars.push(id.to_string());
            }
        }
    }

    Ok(sidecars)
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

/// The colours the status report uses.
struct StatusColors<'a> {
    scheme: &'a ColorScheme,
}

impl StatusColors<'_> {
    fn bold(&self, text: &str) -> String {
        self.scheme.colorize("bold", text)
    }

    fn green(&self, text: &str) -> String {
        self.scheme.colorize("green", text)
    }

    fn yellow(&self, text: &str) -> String {
        self.scheme.colorize("yellow", text)
    }

    fn red(&self, text: &str) -> String {
        self.scheme.colorize("red", text)
    }

    fn cyan(&self, text: &str) -> String {
        self.scheme.colorize("cyan", text)
    }

    fn magenta(&self, text: &str) -> String {
        self.scheme.colorize("magenta", text)
    }
}

/// Print one labeled value with the labels aligned.
///
/// # Arguments
///
/// * `label` — the name of the value.
/// * `value` — the value itself.
fn field(label: &str, value: &str) {
    println!("  {label:<LABEL_WIDTH$}  {value}");
}

/// Print status in human-readable format.
impl StatusOutput {
    /// Print the report.
    ///
    /// # Arguments
    ///
    /// * `colors` — the colour scheme the report uses.
    pub fn print(&self, colors: &ColorScheme) {
        let palette = StatusColors { scheme: colors };

        match self.model {
            Some(_) if self.container_status.contains("NPU-only") => {
                self.print_npu_only(&palette);
            }
            Some(model) => self.print_running(&palette, model),
            None => self.print_stopped(&palette),
        }
    }

    /// Print the report of a server that runs the NPU models alone.
    fn print_npu_only(&self, colors: &StatusColors<'_>) {
        println!(
            "{} — {}",
            colors.bold("Halogen Flash"),
            colors.yellow("the NPU models alone")
        );
        let port = format!("port {} · the big model is not loaded", self.port);
        field("Version", &port);
        if self.npu_sidecars.is_empty() {
            field(
                "NPU models",
                &colors.yellow("HALOGEN_NPU_MODELS names some, the server answers with none"),
            );
        } else {
            field("NPU models", &self.npu_sidecars.join(", "));
        }
        println!();
        println!("Start the big model: `hfs model use`");
    }

    /// Print the report of a server that runs the full model.
    fn print_running(&self, colors: &StatusColors<'_>, model: ModelKey) {
        println!(
            "{} — {} ({})",
            colors.bold("Halogen Flash"),
            model.label(),
            self.container_status
        );

        let version_str = self
            .version
            .as_deref()
            .map_or_else(String::new, |version| format!("v{version} · "));
        let port = format!("port {}", self.port);
        field("Version", &format!("{}{port}", colors.bold(&version_str)));

        if let Some(last) = self.last_used {
            field("Last used", &last.to_string());
        }

        self.print_context(colors);
        self.print_chats(colors);
        self.print_rates(colors);
        self.print_kv_cache(colors);
        self.print_npu_side(colors);
        self.print_weights(colors);
        self.print_search(colors);
    }

    /// Print the context line.
    fn print_context(&self, colors: &StatusColors<'_>) {
        let Some(ctx) = self.context else {
            return;
        };

        let vision = self.vision.map_or_else(String::new, |on| {
            format!(" · vision {}", if on { "on" } else { "off" })
        });
        let line = format!("{ctx} tokens{vision}");
        field("Context", &colors.bold(&line));
    }

    /// Print the chat line.
    fn print_chats(&self, colors: &StatusColors<'_>) {
        let Some(slots) = self.slots else {
            return;
        };

        let in_flight = self.in_flight.unwrap_or(0);
        let queued = self.queued.unwrap_or(0);
        let chats = format!("{in_flight} of {slots} in use");
        let waiting = if queued > 0 {
            format!(" · {queued} waiting")
        } else {
            String::new()
        };

        let line = if in_flight > 0 || queued > 0 {
            colors.yellow(&format!("{chats}{waiting}"))
        } else {
            colors.green(&format!("{chats}{waiting}"))
        };
        field("Chats", &line);
    }

    /// Print the speed lines.
    fn print_rates(&self, colors: &StatusColors<'_>) {
        if let Some(tok_s) = self.decode_tok_s {
            let rate = format!(
                "{} tok/s average since start",
                colors.green(&format!("{tok_s:.1}"))
            );
            field("Decode", &rate);
        }

        if let Some(prompt_tok_s) = self.prompt_tok_s
            && let Some(prompt_total) = self.prompt_tokens_total
            && let Some(gen_total) = self.generated_tokens_total
        {
            let line = format!(
                "{} prompt at {} tok/s · {} generated",
                colors.cyan(&fmt_num(prompt_total)),
                colors.green(&format!("{prompt_tok_s:.0}")),
                colors.magenta(&fmt_num(gen_total))
            );
            field("Served", &line);
        }
    }

    /// Print the KV cache line.
    fn print_kv_cache(&self, colors: &StatusColors<'_>) {
        let (Some(kv_type), Some(pool)) = (&self.kv_cache_type, self.kv_pool_positions) else {
            return;
        };

        let Some(used) = self.kv_used_positions else {
            let line = colors.green(&format!("{kv_type} · pool {} positions", fmt_num(pool)));
            field("KV cache", &line);
            return;
        };

        let percent = used.saturating_mul(100).checked_div(pool).unwrap_or(0);
        let text = format!(
            "{} · {} of {} positions ({percent}%)",
            kv_type,
            fmt_num(used),
            fmt_num(pool)
        );
        let line = if percent < 70 {
            colors.green(&text)
        } else if percent < 90 {
            colors.yellow(&text)
        } else {
            colors.red(&text)
        };
        field("KV cache", &line);
    }

    /// Print the NPU side lines.
    fn print_npu_side(&self, colors: &StatusColors<'_>) {
        if !self.npu_sidecars.is_empty() {
            let line = colors.green(&format!(
                "{} loaded · {}",
                self.npu_sidecars.len(),
                self.npu_sidecars.join(", ")
            ));
            field("NPU models", &line);
        }

        if self.npu_wanted_but_no_device {
            field(
                "NPU models",
                &colors.yellow("HALOGEN_NPU_MODELS names some, the machine has no device yet"),
            );
        }
    }

    /// Print the weights line.
    fn print_weights(&self, colors: &StatusColors<'_>) {
        let Some(freshness) = &self.weights_freshness else {
            return;
        };

        match freshness.as_str() {
            "current" => field(
                "Model files",
                &colors.green("current — the same as the listing on Hugging Face"),
            ),
            "changed" => field(
                "Model files",
                &colors.yellow("the listing on Hugging Face changed — run `hfs setup` to repair"),
            ),
            _ => {}
        }
    }

    /// Print the web search line.
    fn print_search(&self, colors: &StatusColors<'_>) {
        let line = match self.search_status {
            SearchStatus::Running => colors.green("on — the local service answers"),
            SearchStatus::Stopped => colors.yellow("off — stopped. Start it: hfs search start"),
            SearchStatus::NotSetup => colors.yellow("off — not set up: hfs search install"),
        };
        field("Web search", &line);
    }

    /// Print the report of a machine where no model runs.
    fn print_stopped(&self, colors: &StatusColors<'_>) {
        println!("Halogen Flash — {}", colors.yellow("not running"));
        println!();
        if let Some(last) = self.last_used {
            println!("The last-used model is {last}.");
            println!("Start it: `hfs model use`   (or `hfs model use {last}`)");
        } else if crate::server::setup_running() {
            println!("The setup runs right now. Watch it: `hfs status`");
        } else if !config_exists() {
            println!(
                "This machine is not set up yet. Run `hfs init` to fetch the server and {}.",
                ModelKey::Qwen.label()
            );
        } else {
            println!("No model was chosen yet.");
            println!("Choose one: `hfs model list`");
            println!("Start it: `hfs model use <model>`");
        }
    }
}

/// Whether the machine carries a configuration.
fn config_exists() -> bool {
    crate::config::Config::load(&crate::config::config_fallback_path()).is_ok()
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
