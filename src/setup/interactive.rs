// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Interactive configuration — prompts for all settings.

use crate::cli::output::{ask, ask_number, ask_yes_no, ask_yes_no_strict, have, info, ok, warn};
use crate::config::Config;
use crate::error::{AppError, AppResult};
use std::path::PathBuf;

/// Run interactive configuration prompts.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run_interactive_config(config: &mut Config, lowvram: bool) -> AppResult<()> {
    info("=== Interactive configuration ===");

    prompt_network(config)?;

    prompt_port(config)?;

    prompt_api_key(config)?;

    prompt_weights_dir(config)?;

    prompt_tuned_profile(config)?;

    prompt_vision(config)?;

    prompt_slots(config)?;

    if lowvram {
        config.halogen_kv8 = Some(true);
        config.halogen_checkpoint = Some("/models/qwen38-flash-next-ht43.hgn".to_string());
        ok("Low VRAM mode: ht43 checkpoint + 8-bit KV cache enabled.");
    }

    prompt_npu_models(config)?;

    Ok(())
}

fn prompt_network(config: &mut Config) -> AppResult<()> {
    info("Network binding:");
    info("  1) 127.0.0.1 — local only (default, recommended)");
    info("  2) 0.0.0.0  — all interfaces (requires API key)");
    info("  3) Custom IPv4 address");

    let choice = ask("Choose", "1")?;
    let bind_host = match choice.as_str() {
        "1" => "127.0.0.1".to_string(),
        "2" => "0.0.0.0".to_string(),
        "3" => {
            let custom = ask("Enter IPv4 address", "")?;
            if !is_valid_ipv4(&custom) {
                return Err(AppError::InvalidArgument {
                    details: "Invalid IPv4 address".to_string(),
                });
            }
            custom
        }
        _ => {
            return Err(AppError::InvalidArgument {
                details: "Invalid choice".to_string(),
            });
        }
    };

    config.bind_host = Some(bind_host.clone());
    ok(&format!("Bind host: {bind_host}"));
    Ok(())
}

fn prompt_port(config: &mut Config) -> AppResult<()> {
    let port = ask_number("API port", 8731)?;
    let port = u16::try_from(port).map_err(|_| AppError::InvalidArgument {
        details: "Port must be 1024-65535".to_string(),
    })?;
    if !(1024..=65535).contains(&port) {
        return Err(AppError::InvalidArgument {
            details: "Port must be 1024-65535".to_string(),
        });
    }
    config.port = Some(port);
    ok(&format!("Port: {port}"));
    Ok(())
}

fn prompt_api_key(config: &mut Config) -> AppResult<()> {
    if config.halogen_api_key.is_some() {
        ok("API key: already configured (preserved)");
        return Ok(());
    }

    info("API key:");
    info("  The server can require an API key on the API port.");
    info("  Clients send it as 'Authorization: Bearer <key>' or 'x-api-key: <key>'.");
    info("  /health stays open; all other routes return 401 without a key.");

    if ask_yes_no("Generate an API key?", true)? {
        let key = generate_api_key()?;
        config.halogen_api_key = Some(key.clone());
        ok(&format!(
            "API key generated: {}",
            crate::cli::output::mask_secret(&key)
        ));
    } else {
        config.halogen_api_key = Some(String::new()); // Empty means no key
        warn("No API key set. Anyone who can reach the server can use it.");
    }
    Ok(())
}

fn prompt_weights_dir(config: &mut Config) -> AppResult<()> {
    let default_dir = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join("models/halogen/qwen");

    let dir = ask("Weights directory", &default_dir.to_string_lossy())?;
    let path = PathBuf::from(dir);

    if !path.is_absolute() {
        return Err(AppError::InvalidArgument {
            details: "Weights directory must be an absolute path".to_string(),
        });
    }

    config.models_dir = Some(path.clone());
    ok(&format!("Weights directory: {}", path.display()));
    Ok(())
}

fn prompt_tuned_profile(_config: &mut Config) -> AppResult<()> {
    if !have("tuned-adm") {
        warn("tuned-adm not available, skipping profile selection.");
        return Ok(());
    }

    info("CPU governor profile (tuned):");
    info("  The 'accelerator-performance' profile maximizes throughput.");
    info("  It sets CPU governor to performance and disables C-states.");

    if ask_yes_no("Apply accelerator-performance profile?", true)? {
        let output = std::process::Command::new("sudo")
            .args(["tuned-adm", "profile", "accelerator-performance"])
            .output()?;
        if output.status.success() {
            ok("Profile applied: accelerator-performance");
        } else {
            warn("Failed to apply profile. You can run it manually later:");
            warn("  sudo tuned-adm profile accelerator-performance");
        }
    }
    Ok(())
}

fn prompt_vision(config: &mut Config) -> AppResult<()> {
    info("Vision support:");
    info("  Enables image input on /v1/chat/completions and /v1/responses.");
    info("  Requires the vision sidecar (~0.84 GiB) alongside the checkpoint.");

    let vision = ask_yes_no("Enable vision tower?", false)?;
    config.halogen_vision_tower = Some(vision);
    ok(&format!(
        "Vision: {}",
        if vision { "enabled" } else { "disabled" }
    ));
    Ok(())
}

fn prompt_slots(config: &mut Config) -> AppResult<()> {
    info("KV slots (concurrent conversations):");
    info("  Each slot holds one conversation's KV cache.");
    info("  Default: 4 (total throughput peaks around 8).");
    info("  More than 8: each stream gets slower, total throughput stops growing.");

    let slots = ask_number("KV slots", 4)?;
    if !(1..=64).contains(&slots) {
        return Err(AppError::InvalidArgument {
            details: "Slots must be 1-64".to_string(),
        });
    }
    if slots > 8 {
        warn(&format!(
            "More than 8 slots ({slots}): past 8 total throughput stops growing — each stream gets slower."
        ));
        if !ask_yes_no_strict("Continue with >8 slots?", false)? {
            return prompt_slots(config);
        }
    }
    config.halogen_kv_slots =
        Some(u32::try_from(slots).map_err(|_| AppError::InvalidArgument {
            details: "Slots must be 1-64".to_string(),
        })?);
    ok(&format!("KV slots: {slots}"));
    Ok(())
}

fn prompt_npu_models(config: &mut Config) -> AppResult<()> {
    use crate::registry::npu::npu_device_for_container;

    let device = npu_device_for_container(config);
    if device.is_none() {
        info("NPU device not found (/dev/accel/accel0). Skipping NPU model selection.");
        info("Run 'hfs npu host-check' to see what's needed.");
        return Ok(());
    }

    info("NPU sidecar models (run on Ryzen AI NPU beside the main model):");
    info("  Available models (from halogen-flash-server docs):");
    info("    decider-0.8b       — decisions (Qwen3.5-0.8B classifier)");
    info("    decider-4b       — better decisions (Qwen3.5-4B)");
    info("    d3-lite          — Decision 3.0 with images (Qwen3.5-0.8B)");
    info("    d3-nano          — Decision 3.0 with images (Qwen3.5-2B)");
    info("    qwen3-embedding-0.6b — embeddings");
    info("    qwen3-embedding-4b — better embeddings");
    info("    embeddinggemma-2 — text/images/audio in one space");
    info("    wemm-embedding-4b — text/images embeddings");
    info("    qwen3-reranker-0.6b — reranking");
    info("    qwen3-reranker-4b — better reranking");
    info("    qwen3guard-gen-0.6b — moderation");
    info("    qwen3guard-stream-0.6b — streaming guard");
    info("    qwen3.5-2b       — text generation (summaries, short jobs)");
    info("    flux2-klein-4b   — image generation (256x256 to 1024x1024)");
    info("    qwen3-asr-0.6b   — speech to text");
    info("    qwen3-asr-1.7b   — better speech to text");
    info("    qwen3-tts-0.6b-customvoice — text to speech");
    info("    qwen3-tts-1.7b-customvoice — better text to speech");

    if ask_yes_no("Configure NPU sidecar models?", false)? {
        let models = ask(
            "Enter model IDs (comma-separated)",
            "decider-0.8b,qwen3-embedding-0.6b,qwen3-reranker-0.6b",
        )?;
        config.halogen_npu_models = Some(models.trim().to_string());
        ok(&format!("NPU models: {}", models.trim()));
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
                return false; // No leading zeros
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

/// Ask if user wants to download weights now.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn should_download_weights() -> AppResult<bool> {
    use crate::cli::output::{ask_yes_no, info};
    info("Weights download:");
    info("  The Qwen3.8-Flash-Next weights are ~110 GiB (v2) or ~102 GiB (ht43).");
    info("  They will be downloaded from Hugging Face (resumable).");
    ask_yes_no("Download weights now?", true)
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
        assert!(!is_valid_ipv4("01.0.0.1")); // Leading zero
        assert!(!is_valid_ipv4("192.168.1.256"));
    }

    #[test]
    fn test_generate_api_key() {
        let key = generate_api_key().expect("key generation");
        assert!(key.starts_with("hl-gn-"));
        assert_eq!(key.len(), 30); // "hl-gn-" + 24 hex chars
    }
}
