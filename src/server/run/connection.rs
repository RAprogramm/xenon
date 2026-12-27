// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Show how to reach the model once the container starts.

use std::path::Path;

use crate::{
    cli::output::mask_secret,
    config::{Config, images::image_display},
    registry::ContainerSpec,
    weights::{WeightsCheck, loom_package_name, selected_checkpoint}
};

/// The URL the chat endpoint answers on.
///
/// # Arguments
///
/// * `host` — the host clients reach the server on.
/// * `port` — the port the server listens on.
#[must_use]
pub fn chat_endpoint(host: &str, port: u16) -> String {
    format!("http://{host}:{port}/v1/chat/completions")
}

/// Print connection info.
///
/// The `package` argument names the Loom program folder the start serves,
/// when it serves one: the block then names the program and the id it
/// answers as, and skips the facts a package does not carry. The `weights`
/// argument carries the weights check of a regular start, when it ran one.
pub fn print_connection_info(
    config: &Config,
    spec: &ContainerSpec,
    kv8_on: bool,
    npu_models: Option<&str>,
    package: Option<&Path>,
    weights: Option<&(WeightsCheck, u64)>
) {
    use crate::cli::output::{field, scheme};
    let colors = scheme();
    let bind_host = config.resolved_string("BIND_HOST", "BIND_HOST", "127.0.0.1");
    let port = config.server_port();
    let display_host = if bind_host == "0.0.0.0" {
        detect_local_ip().unwrap_or_else(|| "0.0.0.0".to_string())
    } else {
        bind_host.clone()
    };
    let version_display = image_display(&spec.image);
    let title = package.map_or_else(
        || crate::registry::models::ModelLabel::Qwen38FlashNext.to_string(),
        |dir| loom_package_name(config, dir)
    );
    crate::term_err!();
    crate::term_err!("Xenon — {}", colors.colorize("bold", &title));
    crate::term_err!();
    field("Version", &version_display);
    if let Some(dir) = package {
        field("Model files", &dir.display().to_string());
        field("Model", &loom_package_name(config, dir));
        field(
            "Chats at once",
            &config.halogen_kv_slots.map_or_else(
                || "the program's preset".to_string(),
                |slots| slots.to_string()
            )
        );
    } else {
        field(
            "Model files",
            &config
                .models_dir
                .as_ref()
                .map_or_else(|| "-".to_string(), |path| path.display().to_string())
        );
        field("Model", &selected_checkpoint(config));
        field(
            "Chats at once",
            &config
                .resolved_value::<u32>("HALOGEN_KV_SLOTS", "HALOGEN_KV_SLOTS", 4)
                .to_string()
        );
        field(
            "Vision file",
            if config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false) {
                "in use"
            } else {
                "not in use"
            }
        );
        field("KV cache", if kv8_on { "8-bit" } else { "16-bit" });
    }
    if let Some(models) = npu_models {
        field("NPU models", models);
    }
    crate::term_err!();
    if package.is_some() {
        crate::term_err!(
            "  The first start compiles the program; it takes longer than a later one."
        );
        crate::term_err!();
    }
    field("Endpoint", &chat_endpoint(&display_host, port));
    field("Health", &format!("http://{display_host}:{port}/health"));
    if let Some(key) = &config.halogen_api_key {
        if !key.is_empty() {
            field("API key", &mask_secret(key));
            crate::term_err!("  Clients send it as   Authorization: Bearer <key>");
            crate::term_err!("                   or  x-api-key: <key>");
        }
    } else if bind_host != "127.0.0.1" {
        crate::term_err!();
        crate::term_err!(
            "  ! Anyone who can reach {display_host} can use this server: it answers without a key."
        );
        crate::term_err!("  Run `xenon upgrade --models` to add one.");
    }
    crate::term_err!();
    crate::term_err!("  Stop:      Ctrl + C");
    crate::term_err!("             OR run `xenon stop` from another terminal");
    crate::term_err!();
    if let Some((weights_status, download_gib)) = weights
        && weights_status.has_errors
    {
        crate::term_err!(
            "  The model files are not complete: this start downloads them (~{download_gib} GiB,"
        );
        crate::term_err!("  resumes if interrupted) and then loads them for minutes.");
    }
    crate::term_err!();
}

fn detect_local_ip() -> Option<String> {
    let output = std::process::Command::new("hostname")
        .args(["-I"])
        .output()
        .ok()?;
    let ips = String::from_utf8_lossy(&output.stdout);
    ips.split_whitespace()
        .next()
        .map(std::string::ToString::to_string)
}
