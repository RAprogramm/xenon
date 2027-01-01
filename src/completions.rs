// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Shell completion — the registration script and the model candidates.
//!
//! `xenon completions <shell>` prints the script the shell profile sources. The
//! script makes the shell call the binary on every TAB, and the binary answers
//! with the candidates that fit the command: the models that are installed for
//! `model use`, the models that are missing for `model install`, and so on.

mod nu;

use std::{
    env::var,
    ffi::OsStr,
    fs::{create_dir_all, read_to_string},
    io::stdout
};

use clap_complete::{
    engine::{ArgValueCompleter, CompletionCandidate},
    env::Shells
};
use xenon_models::catalog::Task;

use crate::{
    cli::output::{hint, ok},
    config::{Config, source_path},
    error::{AppError, AppResult},
    model_catalog::info,
    registry::{local::load, model_state}
};

/// The shells the completion script exists for, by name.
#[must_use]
pub fn shell_names() -> Vec<&'static str> {
    crate::cli::args::ShellKind::ALL
        .iter()
        .map(crate::cli::args::ShellKind::as_str)
        .collect()
}

/// The environment variable the registration and the binary agree on.
const COMPLETE_VAR: &str = "COMPLETE";

/// Print the completion script for one shell.
///
/// The user sources the output in the shell profile, for example
/// `source <(xenon completions bash)` in `~/.bashrc`. Nushell prints a module
/// file to save and source from `config.nu` instead.
///
/// # Arguments
///
/// * `shell` — the name of the shell: `bash`, `elvish`, `fish`, `nu`,
///   `powershell` or `zsh`.
///
/// # Errors
///
/// Returns an error when the shell name is unknown or the script cannot be
/// written.
pub fn print(shell: &str) -> AppResult<()> {
    let mut stdout = stdout();
    write_script(shell, &mut stdout)
}

/// Install the completion for one shell.
///
/// The file lands where the shell reads it: bash and fish into their
/// completion folders, nushell into the vendor autoload folder that loads at
/// every start. When a shell needs a profile change, the exact lines are
/// added to the profile — marked and idempotent, never twice.
///
/// # Arguments
///
/// * `shell` — the shell the completion is installed for.
///
/// # Errors
///
/// Returns an error when the script cannot be written or the profile cannot
/// be read.
pub fn install(shell: crate::cli::args::ShellKind) -> AppResult<()> {
    let home = dirs::home_dir().ok_or_else(|| AppError::Generic {
        message: "the home directory is not set".to_string()
    })?;
    let report = match shell {
        crate::cli::args::ShellKind::Bash => install_bash(&home)?,
        crate::cli::args::ShellKind::Zsh => install_zsh(&home)?,
        crate::cli::args::ShellKind::Fish => install_fish(&home)?,
        crate::cli::args::ShellKind::Nushell => install_nu(&home)?,
        crate::cli::args::ShellKind::Powershell => {
            hint(
                "Add the output of `xenon completions powershell | Out-String | Invoke-Expression` \
                to $PROFILE."
            );
            String::new()
        }
        crate::cli::args::ShellKind::Elvish => {
            hint("Add `eval (E:COMPLETE=elvish xenon | slurp)` to rc.elv.");
            String::new()
        }
    };
    if !report.is_empty() {
        ok(&report);
    }
    Ok(())
}

/// The bash installation: the user completion folder, the profile fallback.
fn install_bash(home: &std::path::Path) -> AppResult<String> {
    let dir = home.join(".local/share/bash-completion/completions");
    create_dir_all(&dir)?;
    let file = dir.join("xenon");
    write_script("bash", &mut std::fs::File::create(&file)?)?;
    if std::path::Path::new("/usr/share/bash-completion/bash_completion").exists()
        || std::path::Path::new("/etc/profile.d/bash_completion.sh").exists()
    {
        return Ok(format!(
            "The completion is in {}. bash-completion loads it on the first TAB — open a new \
             shell.",
            file.display()
        ));
    }
    let bashrc = home.join(".bashrc");
    let line = format!(
        "\n# xenon completions (added by xenon)\n[ -f {file} ] && source {file}\n",
        file = file.display()
    );
    append_profile_line(&bashrc, "xenon completions (added by xenon)", &line)?;
    Ok(format!(
        "The completion is in {file} and ~/.bashrc sources it — open a new shell or run \
         `source {file}` now.",
        file = file.display()
    ))
}

/// The zsh installation: the fpath folder plus the compinit lines.
fn install_zsh(home: &std::path::Path) -> AppResult<String> {
    let dir = home.join(".zfunc");
    create_dir_all(&dir)?;
    let file = dir.join("_xenon");
    write_script("zsh", &mut std::fs::File::create(&file)?)?;
    let zshrc = home.join(".zshrc");
    let lines = format!(
        "\n# xenon completions (added by xenon)\nfpath=({dir} $fpath)\nautoload -Uz compinit \
         && compinit\n",
        dir = dir.display()
    );
    append_profile_line(&zshrc, "xenon completions (added by xenon)", &lines)?;
    Ok(format!(
        "The completion is in {file}, ~/.zshrc carries the fpath and compinit lines — open a \
         new shell.",
        file = file.display()
    ))
}

/// The fish installation: the completions folder fish autoloads.
fn install_fish(home: &std::path::Path) -> AppResult<String> {
    let dir = home.join(".config/fish/completions");
    create_dir_all(&dir)?;
    let file = dir.join("xenon.fish");
    write_script("fish", &mut std::fs::File::create(&file)?)?;
    Ok(format!(
        "The completion is in {file}. fish loads it on the next start.",
        file = file.display()
    ))
}

/// The nushell installation: the vendor autoload folder.
///
/// Nushell 0.95+ sources every file in `$nu.data-dir/vendor/autoload` at
/// startup, so no config.nu edit is needed.
fn install_nu(home: &std::path::Path) -> AppResult<String> {
    let data =
        var("XDG_DATA_HOME").map_or_else(|_| home.join(".local/share"), std::path::PathBuf::from);
    let dir = data.join("nushell/vendor/autoload");
    create_dir_all(&dir)?;
    let file = dir.join("xenon-completions.nu");
    write_script("nu", &mut std::fs::File::create(&file)?)?;
    Ok(format!(
        "The completion is in {file}. Nushell 0.95+ loads it at every start.",
        file = file.display()
    ))
}

/// Append the lines to a profile file once.
///
/// The marker keeps the edit idempotent: when the file already carries it,
/// nothing is written.
///
/// # Errors
///
/// Returns an error when the file cannot be read or written.
fn append_profile_line(path: &std::path::Path, marker: &str, lines: &str) -> AppResult<()> {
    use std::io::Write as _;
    let current = read_to_string(path).unwrap_or_default();
    if current.contains(marker) {
        return Ok(());
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(lines.as_bytes())?;
    Ok(())
}

/// Write the completion script for one shell into the buffer.
///
/// # Arguments
///
/// * `shell` — the name of the shell the script registers the completion for.
/// * `buf` — the buffer the script is written into.
///
/// # Errors
///
/// Returns an error when the shell name is unknown or the script cannot be
/// written.
pub fn write_script<W: std::io::Write>(shell: &str, buf: &mut W) -> AppResult<()> {
    if shell == crate::cli::args::ShellKind::Nushell.as_str() {
        buf.write_all(nu::script().as_bytes())?;
        return Ok(());
    }
    let shells = Shells::builtins();
    let completer = shells
        .completer(shell)
        .ok_or_else(|| AppError::InvalidArgument {
            details: format!(
                "unknown shell `{shell}`, expected one of: {}",
                shell_names().join(", ")
            )
        })?;
    completer
        .write_registration(COMPLETE_VAR, "xenon", "xenon", "xenon", buf)
        .map_err(|error| AppError::Generic {
            message: format!("cannot write the registration script: {error}")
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
/// `model install` downloads the models that are not complete yet, so those
/// are the candidates.
#[must_use]
pub fn available_model_completer() -> ArgValueCompleter {
    ArgValueCompleter::new(|current: &OsStr| model_candidates(current, false))
}

/// The model candidates that match `current` and sit in the wanted state.
///
/// The wanted state is `installed` for the commands that act on models the
/// machine already holds, and "not complete" for the one that downloads: a
/// partial model stays a candidate there, because installing it finishes
/// the download instead of starting over.
///
/// Every candidate inserts the CLI key the commands accept, and carries the
/// line the shell shows beside it: the label of the model, the tasks it
/// serves, and the state it is in — so a TAB types a value that resolves and
/// still answers what the model is.
fn model_candidates(current: &OsStr, installed: bool) -> Vec<CompletionCandidate> {
    let prefix = current.to_string_lossy();
    let config = loaded_config();
    let stock = crate::registry::MODEL_KEYS.iter().filter(|key| {
        let state = model_state(**key, &config);
        if installed {
            state.on_disk()
        } else {
            state != crate::registry::ModelState::Complete
        }
    });
    let added = load()
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| entry.is_downloaded(&config) == installed);
    stock
        .map(|key| {
            let state = if installed { "installed" } else { "available" };
            let tasks = info(key.as_str()).map_or(&[] as &[Task], |entry| entry.tasks);
            let label = key.label().to_string();
            candidate(key.as_str(), &label, tasks, state)
        })
        .chain(added.map(|entry| {
            let state = if installed { "installed" } else { "available" };
            candidate(
                entry.model.key.as_str(),
                entry.model.label.as_str(),
                &[entry.task],
                state
            )
        }))
        .filter(|candidate| {
            candidate
                .get_value()
                .to_string_lossy()
                .starts_with(prefix.as_ref())
        })
        .collect()
}

/// The completion candidate of one model.
///
/// The value the shell inserts is the CLI key the commands accept; the line
/// the shell shows beside it is the human label, the tasks, and the state.
fn candidate(value: &str, display: &str, tasks: &[Task], state: &str) -> CompletionCandidate {
    let served = tasks
        .iter()
        .map(Task::as_str)
        .collect::<Vec<_>>()
        .join(" · ");
    let help = if served.is_empty() {
        format!("{display} · {state}")
    } else {
        format!("{display} · {served} · {state}")
    };
    CompletionCandidate::new(value).help(Some(help.into()))
}

/// The configuration the candidates read the model folders from.
///
/// The load ignores unknown keys, the way the CLI loads the configuration,
/// so a file the binary does not know completely still yields the model
/// candidates; the environment is the fallback when it cannot be read.
fn loaded_config() -> Config {
    Config::load_ignoring_unknown_keys(&source_path())
        .unwrap_or_else(|_| Config::from_environment().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use crate::registry::{MODEL_KEYS, ModelKey};

    #[test]
    fn test_generate_rejects_unknown_shell() {
        assert!(print("tcsh").is_err());
    }

    #[test]
    fn test_registration_names_the_binary_and_the_variable() {
        let mut script = Vec::new();
        write_script("bash", &mut script).expect("the bash registration writes");
        let script = String::from_utf8(script).expect("the script is UTF-8");
        assert!(script.contains("xenon"));
        assert!(script.contains(COMPLETE_VAR));
    }

    #[test]
    fn test_installed_completer_lists_only_installed() {
        let candidates = model_candidates(OsStr::new(""), true);
        for candidate in &candidates {
            let help = candidate
                .get_help()
                .map_or_else(String::new, std::string::ToString::to_string);
            assert!(help.contains("installed"));
        }
    }

    #[test]
    fn the_candidate_line_shows_the_label_the_tasks_and_the_state() {
        let chat = candidate(
            "qwen4-35b",
            "Qwen4-35B-A3B",
            &[Task::Chat, Task::Image],
            "installed"
        );
        assert_eq!(chat.get_value(), "qwen4-35b");
        assert_eq!(
            chat.get_help()
                .map_or_else(String::new, ToString::to_string),
            "Qwen4-35B-A3B · chat · image · installed"
        );
        let bare = candidate("flint", "Flint", &[], "available");
        assert_eq!(
            bare.get_help()
                .map_or_else(String::new, ToString::to_string),
            "Flint · available"
        );
    }

    #[test]
    fn every_stock_candidate_inserts_a_key_the_command_accepts() {
        for key in MODEL_KEYS {
            let candidate = candidate(key.as_str(), &key.label().to_string(), &[], "installed");
            let value = candidate.get_value().to_string_lossy().into_owned();
            assert_eq!(value, key.as_str());
            assert!(
                ModelKey::from_str(&value).is_ok(),
                "the stock candidate `{value}` must parse as a model key"
            );
        }
    }

    #[test]
    fn no_candidate_inserts_a_label_the_command_rejects() {
        let candidates = model_candidates(OsStr::new(""), true);
        for candidate in &candidates {
            let value = candidate.get_value().to_string_lossy().into_owned();
            for key in MODEL_KEYS {
                assert_ne!(
                    value,
                    key.label().to_string(),
                    "the candidate inserts the label `{value}`; it must insert the CLI key"
                );
            }
        }
    }

    #[test]
    fn test_candidates_match_the_prefix() {
        let candidates = model_candidates(OsStr::new("qwen"), false);
        for candidate in &candidates {
            assert!(candidate.get_value().to_string_lossy().starts_with("qwen"));
        }
    }
}
