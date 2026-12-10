// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Interactive configuration — prompts for all settings.

use std::path::PathBuf;

use crate::{
    cli::output::{ask, ask_number, ask_yes_no, ask_yes_no_strict, have, info, ok, warn},
    config::Config,
    error::{AppError, AppResult}
};

/// The NPU models the server can serve.
const NPU_MODEL_CHOICES: &[(&str, &str)] = &[
    ("decider-0.8b", "decisions (Qwen3.5-0.8B classifier)"),
    ("decider-4b", "better decisions (Qwen3.5-4B)"),
    ("d3-lite", "Decision 3.0 with images (Qwen3.5-0.8B)"),
    ("d3-nano", "Decision 3.0 with images (Qwen3.5-2B)"),
    ("qwen3-embedding-0.6b", "embeddings"),
    ("qwen3-embedding-4b", "better embeddings"),
    ("embeddinggemma-2", "text, images and audio in one space"),
    ("wemm-embedding-4b", "text and image embeddings"),
    ("qwen3-reranker-0.6b", "reranking"),
    ("qwen3-reranker-4b", "better reranking"),
    ("qwen3guard-gen-0.6b", "moderation"),
    ("qwen3guard-stream-0.6b", "streaming guard"),
    ("qwen3.5-2b", "text generation (summaries, short jobs)"),
    ("flux2-klein-4b", "image generation (256x256 to 1024x1024)"),
    ("qwen3-asr-0.6b", "speech to text"),
    ("qwen3-asr-1.7b", "better speech to text"),
    ("qwen3-tts-0.6b-customvoice", "text to speech"),
    ("qwen3-tts-1.7b-customvoice", "better text to speech")
];

/// Run interactive configuration prompts.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run_interactive_config(config: &mut Config, lowvram: bool) -> AppResult<()> {
    let colors = crate::cli::output::scheme();
    println!("{}", colors.colorize("bold", "Configuration"));

    let bind_host = prompt_network(config)?;

    prompt_port(config)?;

    prompt_api_key(config, &bind_host)?;

    prompt_weights_dir(config)?;

    prompt_tuned_profile(config)?;

    prompt_vision(config)?;

    prompt_slots(config)?;

    if lowvram {
        config.halogen_kv8 = Some(true);
        config.halogen_checkpoint = Some("/models/qwen38-flash-next-ht43.hgn".to_string());
        ok("Low memory mode: the ht43 model and the 8-bit KV cache are on.");
    }

    prompt_npu_models(config)?;

    Ok(())
}

/// Print the lines that explain one question.
fn explain(lines: &[&str]) {
    for line in lines {
        info(&format!("  {line}"));
    }
}

fn prompt_network(config: &mut Config) -> AppResult<String> {
    explain(&[
        "1) 127.0.0.1 — local only (default, recommended)",
        "2) 0.0.0.0  — all interfaces (requires an API key)",
        "3) custom IPv4 address"
    ]);

    let choice = ask("Where the server listens", "1")?;
    let bind_host = match choice.as_str() {
        "1" => "127.0.0.1".to_string(),
        "2" => "0.0.0.0".to_string(),
        "3" => {
            let custom = ask("IPv4 address", "")?;
            if !is_valid_ipv4(&custom) {
                return Err(AppError::InvalidArgument {
                    details: "Invalid IPv4 address".to_string()
                });
            }
            custom
        }
        _ => {
            return Err(AppError::InvalidArgument {
                details: "Invalid choice".to_string()
            });
        }
    };

    config.bind_host = Some(bind_host.clone());
    ok(&format!("The server listens on {bind_host}"));
    Ok(bind_host)
}

fn prompt_port(config: &mut Config) -> AppResult<()> {
    let port = ask_number("Port", u64::from(config.port.unwrap_or(8731)))?;
    let port = u16::try_from(port).map_err(|_| AppError::InvalidArgument {
        details: "Port must be 1024-65535".to_string()
    })?;
    if !(1024..=65535).contains(&port) {
        return Err(AppError::InvalidArgument {
            details: "Port must be 1024-65535".to_string()
        });
    }
    config.port = Some(port);
    ok(&format!("The server answers on port {port}"));
    Ok(())
}

fn prompt_api_key(config: &mut Config, bind_host: &str) -> AppResult<()> {
    if config
        .halogen_api_key
        .as_deref()
        .is_some_and(|key| !key.is_empty())
    {
        ok("The API key stays as it is.");
        return Ok(());
    }

    let requires_key = bind_host == "0.0.0.0";

    explain(&[
        "The server can ask for an API key on the API port.",
        "Clients send it as 'Authorization: Bearer <key>' or 'x-api-key: <key>'.",
        "/health stays open; every other route answers 401 without a key."
    ]);

    if requires_key {
        warn("Binding to 0.0.0.0 requires an API key.");
        let key = generate_api_key()?;
        config.halogen_api_key = Some(key.clone());
        ok(&format!(
            "The API key is ready: {}",
            crate::cli::output::mask_secret(&key)
        ));
    } else if ask_yes_no("Generate an API key?", true)? {
        let key = generate_api_key()?;
        config.halogen_api_key = Some(key.clone());
        ok(&format!(
            "The API key is ready: {}",
            crate::cli::output::mask_secret(&key)
        ));
    } else {
        config.halogen_api_key = None;
        warn("No API key: anyone who reaches the server can use it.");
    }
    Ok(())
}

fn prompt_weights_dir(config: &mut Config) -> AppResult<()> {
    let fallback = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join("models/halogen/qwen");
    let default_dir = config.models_dir.clone().unwrap_or(fallback);

    let dir = ask("Where the model files live", &default_dir.to_string_lossy())?;
    let path = PathBuf::from(dir);

    if !path.is_absolute() {
        return Err(AppError::InvalidArgument {
            details: "The model files directory must be an absolute path".to_string()
        });
    }

    config.models_dir = Some(path.clone());
    ok(&format!("The model files live in {}", path.display()));
    Ok(())
}

fn prompt_tuned_profile(_config: &mut Config) -> AppResult<()> {
    if !have("tuned-adm") {
        warn("tuned-adm is not here, so the CPU profile stays as it is.");
        return Ok(());
    }

    explain(&[
        "The 'accelerator-performance' profile maximizes throughput.",
        "It sets the CPU governor to performance and turns off C-states."
    ]);

    if ask_yes_no("Apply the accelerator-performance profile?", true)? {
        let output = std::process::Command::new("sudo")
            .args(["tuned-adm", "profile", "accelerator-performance"])
            .output()?;
        if output.status.success() {
            ok("The profile is on: accelerator-performance");
        } else {
            warn("The profile did not apply. You can set it later:");
            warn("  sudo tuned-adm profile accelerator-performance");
        }
    }
    Ok(())
}

fn prompt_vision(config: &mut Config) -> AppResult<()> {
    explain(&[
        "The vision file takes images on /v1/chat/completions and /v1/responses.",
        "It takes about 0.84 GiB beside the model files."
    ]);

    let vision = ask_yes_no("Take images?", config.halogen_vision_tower.unwrap_or(false))?;
    config.halogen_vision_tower = Some(vision);
    ok(&format!("Images: {}", if vision { "on" } else { "off" }));
    Ok(())
}

fn prompt_slots(config: &mut Config) -> AppResult<()> {
    explain(&[
        "Each chat at once holds one conversation.",
        "The default is 4; the total throughput peaks around 8.",
        "Past 8 each chat gets slower and the total stops growing."
    ]);

    let slots = ask_number(
        "Chats at once",
        u64::from(config.halogen_kv_slots.unwrap_or(4))
    )?;
    if !(1..=64).contains(&slots) {
        return Err(AppError::InvalidArgument {
            details: "Chats at once must be 1-64".to_string()
        });
    }
    if slots > 8 {
        warn(&format!(
            "More than 8 chats at once ({slots}): past 8 the total throughput stops growing."
        ));
        if !ask_yes_no_strict("Keep more than 8?", false)? {
            return prompt_slots(config);
        }
    }
    config.halogen_kv_slots =
        Some(u32::try_from(slots).map_err(|_| AppError::InvalidArgument {
            details: "Chats at once must be 1-64".to_string()
        })?);
    ok(&format!("Chats at once: {slots}"));
    Ok(())
}

fn prompt_npu_models(config: &mut Config) -> AppResult<()> {
    use crate::registry::npu::npu_device_for_container;

    let device = npu_device_for_container(config);
    if device.is_none() {
        info("No NPU device here (/dev/accel/accel0), so no NPU model is named.");
        info("Run `hfs npu host-check` to see what it takes.");
        return Ok(());
    }

    let width = NPU_MODEL_CHOICES
        .iter()
        .map(|(name, _)| name.len())
        .max()
        .unwrap_or(0);
    info("The models the NPU can serve:");
    for (name, description) in NPU_MODEL_CHOICES {
        info(&format!("  {name:<width$}  {description}"));
    }

    if ask_yes_no("Name the NPU models to serve?", false)? {
        let models = ask(
            "Model names, separated by commas",
            "decider-0.8b,qwen3-embedding-0.6b,qwen3-reranker-0.6b"
        )?;
        config.halogen_npu_models = Some(models.trim().to_string());
        ok(&format!("The NPU serves: {}", models.trim()));
    }
    Ok(())
}

fn is_valid_ipv4(ip: &str) -> bool {
    let parts: Vec<&str> = ip.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    for part in parts {
        if let Ok(num) = part.parse::<u8>() {
            if part.starts_with('0') && part.len() > 1 {
                return false;
            }
            let _ = num;
        } else {
            return false;
        }
    }
    true
}

fn generate_api_key() -> AppResult<String> {
    crate::config::loader::generate_api_key()
}

/// Ask if the user wants to download the model files now.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn should_download_weights() -> AppResult<bool> {
    use crate::cli::output::ask_yes_no;
    explain(&[
        "The Qwen3.8-Flash-Next model files take about 110 GiB (v2) or 102 GiB (ht43).",
        "They come from Hugging Face, and the download resumes when it stops."
    ]);
    ask_yes_no("Download the model files now?", true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_valid_ipv4() {
        assert!(is_valid_ipv4("127.0.0.1"));
        assert!(is_valid_ipv4("0.0.0.0"));
        assert!(is_valid_ipv4("192.168.1.100"));
        assert!(!is_valid_ipv4("256.0.0.1"));
        assert!(!is_valid_ipv4("192.168.1"));
        assert!(!is_valid_ipv4("01.0.0.1"));
    }
}
