// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Integration installer — register the local tool with Claude Code and
//! `OpenCode`.

use std::path::PathBuf;

use crate::error::{AppError, AppResult};

/// The repository root that holds the machine-level configuration.
fn config_root() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("halogen-flash")
}

/// The pointer file that records the repository root for the hook.
fn repo_pointer() -> PathBuf {
    config_root().join("repo_root")
}

/// The repository the commands run from.
fn repository_root() -> PathBuf {
    crate::dev::repo_root()
}

/// Record the repository root so the hook can find the binary later.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn write_repo_pointer() -> AppResult<PathBuf> {
    let pointer = repo_pointer();
    std::fs::create_dir_all(config_root())?;
    std::fs::write(&pointer, format!("{}\n", repository_root().display()))?;
    crate::cli::output::info(&format!("The repository path is in {}.", pointer.display()));
    Ok(pointer)
}

/// Install the `OpenCode` command as a symlink to the repository command file.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn install_opencode_command() -> AppResult<()> {
    let source = repository_root().join(".opencode/commands/hfs.md");
    let destination = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("opencode")
        .join("commands")
        .join("hfs.md");

    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }

    if destination.exists() || destination.symlink_metadata().is_ok() {
        std::fs::remove_file(&destination)?;
    }

    #[cfg(unix)]
    std::os::unix::fs::symlink(&source, &destination)?;
    #[cfg(not(unix))]
    std::fs::copy(&source, &destination)?;

    write_repo_pointer()?;
    crate::cli::output::ok(&format!(
        "OpenCode has the /hfs command: {} points at {}",
        destination.display(),
        source.display()
    ));
    Ok(())
}

/// Install the `hfs` binary into the user's local bin directory.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn install_binary_link() -> AppResult<()> {
    let root = repository_root();
    let source = ["target/release/hfs", "target/debug/hfs"]
        .iter()
        .map(|relative| root.join(relative))
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| AppError::Generic {
            message: format!(
                "No built binary in {}. Run `cargo build --release` first.",
                root.join("target").display()
            )
        })?;

    let destination = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local")
        .join("bin")
        .join("hfs");

    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }

    if destination.symlink_metadata().is_ok() {
        std::fs::remove_file(&destination)?;
    }

    #[cfg(unix)]
    std::os::unix::fs::symlink(&source, &destination)?;
    #[cfg(not(unix))]
    std::fs::copy(&source, &destination)?;

    crate::cli::output::ok(&format!(
        "The hfs command is on the path: {} points at {}",
        destination.display(),
        source.display()
    ));
    Ok(())
}

/// Report which integrations are present on this machine.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn status() -> AppResult<()> {
    use crate::cli::output::{field, heading, scheme};
    let colors = scheme();

    let claude = which("claude");
    let opencode = which("opencode");

    heading(
        colors,
        "Integrations — the tools that talk to Halogen Flash"
    );
    println!();
    field(
        "Claude Code",
        &claude.as_ref().map_or_else(
            || colors.colorize("yellow", "not found"),
            |path| colors.colorize("green", &format!("found ({})", path.display()))
        )
    );
    field(
        "OpenCode",
        &opencode.as_ref().map_or_else(
            || colors.colorize("yellow", "not found"),
            |path| colors.colorize("green", &format!("found ({})", path.display()))
        )
    );

    let command = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("opencode")
        .join("commands")
        .join("hfs.md");
    field(
        "OpenCode /hfs",
        &if command.exists() {
            colors.colorize("green", "installed for every project")
        } else {
            colors.colorize("yellow", "not installed for every project")
        }
    );

    let settings = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude")
        .join("settings.json");
    field(
        "Claude settings",
        &if settings.exists() {
            colors.colorize("green", "in place")
        } else {
            colors.colorize("yellow", "not in place")
        }
    );

    Ok(())
}

/// Find an executable on the search path.
fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(program))
        .find(|candidate| candidate.is_file())
}

/// Request the Claude Code marketplace and plugin install.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn install_claude_plugin() -> AppResult<()> {
    if which("claude").is_none() {
        crate::cli::output::info("Claude Code is not on the path — nothing to install for it.");
        return Ok(());
    }

    let repository = repository_root();
    let _ = std::process::Command::new("claude")
        .args(["plugin", "marketplace", "add"])
        .arg(&repository)
        .output();

    let plugin_id =
        std::env::var("HFS_PLUGIN_ID").unwrap_or_else(|_| "hfs@RAprogramm".to_string());
    let _ = std::process::Command::new("claude")
        .args(["plugin", "install", &plugin_id])
        .output();

    crate::cli::output::ok(&format!("Claude Code was asked to install {plugin_id}."));
    Ok(())
}

/// Install every integration that its tool is present for.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn install_all() -> AppResult<()> {
    install_binary_link()?;
    write_repo_pointer()?;

    if which("claude").is_some() {
        install_claude_plugin()?;
    }

    if which("opencode").is_some() {
        install_opencode_command()?;
    }

    crate::cli::output::ok("The integrations are in place.");
    Ok(())
}

/// The pointer file that records the repository root, when it exists.
#[must_use]
pub fn recorded_repo_root() -> Option<PathBuf> {
    let content = std::fs::read_to_string(repo_pointer()).ok()?;
    let path = PathBuf::from(content.trim());
    if path.is_dir() { Some(path) } else { None }
}

/// Ensure the repository root is recorded, and return it.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn ensure_repo_pointer() -> AppResult<PathBuf> {
    if let Some(root) = recorded_repo_root() {
        return Ok(root);
    }
    write_repo_pointer()?;
    Ok(repository_root())
}

/// Report a missing configuration value.
#[must_use]
pub fn missing_configuration(detail: &str) -> AppError {
    AppError::Generic {
        message: detail.to_string()
    }
}
