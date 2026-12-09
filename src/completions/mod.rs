// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Shell completion — the registration script and the model candidates.
//!
//! `hfs completions <shell>` prints the script the shell profile sources. The
//! script makes the shell call the binary on every TAB, and the binary answers
//! with the candidates that fit the command: the models that are installed for
//! `model use`, the models that are missing for `model install`, and so on.

use crate::config::Config;
use crate::error::{AppError, AppResult};
use clap_complete::engine::{ArgValueCompleter, CompletionCandidate};
use clap_complete::env::Shells;
use std::ffi::OsStr;
use std::path::PathBuf;

/// The shells the registration script exists for.
pub const SHELLS: &[&str] = &["bash", "elvish", "fish", "powershell", "zsh"];

/// The environment variable the registration and the binary agree on.
const COMPLETE_VAR: &str = "COMPLETE";

/// Print the registration script for one shell.
///
/// The user sources the output in the shell profile, for example
/// `source <(hfs completions bash)` in `~/.bashrc`.
///
/// # Arguments
///
/// * `shell` — the name of the shell: `bash`, `elvish`, `fish`,
///   `powershell` or `zsh`.
///
/// # Errors
///
/// Returns an error when the shell name is unknown or the script cannot be
/// written.
pub fn generate(shell: &str) -> AppResult<()> {
    let completer =
        Shells::builtins()
            .completer(shell)
            .ok_or_else(|| AppError::InvalidArgument {
                details: format!(
                    "unknown shell `{shell}`, expected one of: {}",
                    SHELLS.join(", ")
                ),
            })?;

    completer
        .write_registration(COMPLETE_VAR, "hfs", "hfs", "hfs", &mut std::io::stdout())
        .map_err(|error| AppError::Generic {
            message: format!("cannot write the registration script: {error}"),
        })
}

/// The completer for a model argument the command needs installed.
///
/// `model use`, `model remove` and `model detail` only work on the models
/// that are on disk, so those are the candidates.
#[must_use]
pub fn installed_model_completer() -> ArgValueCompleter {
    ArgValueCompleter::new(|current: &OsStr| model_candidates(current, true))
}

/// The completer for a model argument the command needs missing.
///
/// `model install` downloads the models that are not on disk, so those are
/// the candidates.
#[must_use]
pub fn available_model_completer() -> ArgValueCompleter {
    ArgValueCompleter::new(|current: &OsStr| model_candidates(current, false))
}

/// The model candidates that match `current` and sit in the wanted state.
fn model_candidates(current: &OsStr, installed: bool) -> Vec<CompletionCandidate> {
    let prefix = current.to_string_lossy();
    let config = loaded_config();

    crate::registry::MODEL_KEYS
        .iter()
        .filter(|key| crate::registry::model_installed(**key, &config) == installed)
        .map(|key| {
            let state = if installed { "installed" } else { "available" };
            CompletionCandidate::new(key.as_str())
                .help(Some(format!("{} · {state}", key.label()).into()))
        })
        .filter(|candidate| candidate.get_value().to_string_lossy().starts_with(&prefix))
        .collect()
}

/// The configuration the candidates read the model folders from.
fn loaded_config() -> Config {
    let local = PathBuf::from("config.env");
    let fallback = crate::config::config_fallback_path();
    Config::load_with_fallback(&local, &fallback).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_rejects_unknown_shell() {
        assert!(generate("tcsh").is_err());
    }

    #[test]
    fn test_generate_prints_bash_registration() {
        let output = std::process::Command::new("bash").arg("-c").arg("true");
        let _ = output;
        let script = script_for("bash");
        assert!(script.contains("hfs"));
    }

    #[test]
    fn test_installed_completer_lists_only_installed() {
        let candidates = model_candidates(OsStr::new(""), true);
        for candidate in &candidates {
            let help = candidate
                .get_help()
                .map(|h| h.to_string())
                .unwrap_or_default();
            assert!(help.contains("installed"));
        }
    }

    #[test]
    fn test_candidates_match_the_prefix() {
        let candidates = model_candidates(OsStr::new("qwen"), false);
        for candidate in &candidates {
            assert!(candidate.get_value().to_string_lossy().starts_with("qwen"));
        }
    }

    fn script_for(shell: &str) -> String {
        use std::process::Stdio;
        let child = std::process::Command::new(env!("CARGO_BIN_EXE_hfs"))
            .args(["completions", shell])
            .stdout(Stdio::piped())
            .spawn();
        match child {
            Ok(mut child) => {
                let mut out = String::new();
                let _ = std::io::Read::read_to_string(
                    child.stdout.as_mut().expect("piped stdout"),
                    &mut out,
                );
                let _ = child.wait();
                out
            }
            Err(_) => String::new(),
        }
    }
}
