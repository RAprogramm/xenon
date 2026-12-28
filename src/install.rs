// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The local install: build the release binary and put an independent copy
//! where the shell finds it.

use std::{
    fs::{copy, create_dir_all, metadata, read_dir, remove_file, rename},
    path::{Path, PathBuf},
    time::SystemTime
};

use crate::{
    cli::output::{ok, warn},
    completions::install,
    error::{AppError, AppResult},
    repo::{repo_root, run_command}
};

/// The path the CLI is installed at.
#[must_use]
pub fn installed_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("/"))
        .join(".local/bin/xenon")
}

/// What is newer than the installed CLI, when something is.
///
/// The check compares the installed binary with the repository sources and
/// the last release build. `None` means the installed CLI is up to date.
#[must_use]
pub fn staleness() -> Option<String> {
    let dest = installed_path();
    let Ok(dest_mtime) = metadata(&dest).and_then(|meta| meta.modified()) else {
        return Some("not installed — `xenon upgrade --cli` puts it in ~/.local/bin".to_string());
    };
    let root = repo_root();
    let mut newest = None;
    newest_in(&root.join("src"), &mut newest);
    for file in ["Cargo.toml", "Cargo.lock"] {
        newest_touch(&root.join(file), &mut newest);
    }
    newest_touch(&root.join("target/release/xenon"), &mut newest);
    if newest.is_some_and(|mtime| mtime > dest_mtime) {
        Some("older than the repository — run `xenon upgrade --cli`".to_string())
    } else {
        None
    }
}

/// Track the newest modification time inside a directory tree.
fn newest_in(dir: &Path, newest: &mut Option<SystemTime>) {
    let Ok(entries) = read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            newest_in(&entry.path(), newest);
        } else if let Ok(mtime) = meta.modified()
            && newest.is_none_or(|current| mtime > current)
        {
            *newest = Some(mtime);
        }
    }
}

/// Track the modification time of a single file when it is the newest.
fn newest_touch(path: &Path, newest: &mut Option<SystemTime>) {
    if let Ok(mtime) = metadata(path).and_then(|meta| meta.modified())
        && newest.is_none_or(|current| mtime > current)
    {
        *newest = Some(mtime);
    }
}

/// Build the release binary and install it into the user bin directory.
///
/// The copy lands through a temporary file and a rename, so the installed
/// binary never shares an inode with the build directory and a rebuild can
/// never leave it stale.
///
/// # Errors
///
/// Returns an error when the build fails or the binary cannot be copied.
pub fn run() -> AppResult<()> {
    if !run_command("cargo", &["build", "--release", "--quiet"])? {
        return Err(AppError::Generic {
            message: "the release build failed".to_string()
        });
    }
    let built = repo_root().join("target/release/xenon");
    let dest = installed_path();
    let dest_dir = dest.parent().map_or_else(
        || std::path::PathBuf::from("/"),
        std::path::Path::to_path_buf
    );
    create_dir_all(&dest_dir)?;
    let temp = dest_dir.join("xenon.tmp");
    copy(&built, &temp)?;
    if let Err(error) = rename(&temp, &dest) {
        let _ = remove_file(&temp);
        return Err(AppError::Generic {
            message: format!("cannot install the binary into {}: {error}", dest.display())
        });
    }
    ok(&format!(
        "xenon is in {} now. The build stays in target/release.",
        dest.display()
    ));
    install_widget();
    install_completions();
    Ok(())
}

/// Write the completion the shell of this install reads.
///
/// The completion is what the shell offers on TAB: the models by name, each
/// with the task it serves and the state it is in. A shell xenon cannot name
/// skips the step, the way the widget step does — the install never fails
/// over a completion.
fn install_completions() {
    let Some(kind) = crate::cli::args::ShellKind::detect() else {
        return;
    };
    if let Err(error) = install(kind) {
        warn(&format!("The completion was not installed: {error}"));
    }
}

/// The folder the Mandara development widgets are deployed into.
fn widget_dev_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|data| data.join("mandara/plugins-dev/xenon-status"))
}

/// The wasm32-wasip2 target, when the toolchain has it.
fn wasm_target_installed() -> bool {
    std::process::Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).contains("wasm32-wasip2"))
}

/// Build the Mandara widget and deploy it next to the plugin the host
/// loads from `plugins-dev`.
///
/// The widget is optional: a machine without the wasm toolchain or without
/// the Mandara plugins folder skips the step with a note, never an error.
fn install_widget() {
    let Some(dest_dir) = widget_dev_dir().filter(|dir| dir.exists()) else {
        return;
    };
    if !wasm_target_installed() {
        warn("The widget was not built: wasm32-wasip2 is not in the toolchain.");
        return;
    }
    let Ok(built_ok) = run_command(
        "cargo",
        &[
            "build",
            "--release",
            "--target",
            "wasm32-wasip2",
            "-p",
            "mandara-xenon-status",
            "--quiet"
        ]
    ) else {
        warn("The widget was not built: the wasm build failed.");
        return;
    };
    if !built_ok {
        warn("The widget was not built: the wasm build failed.");
        return;
    }
    let built = repo_root().join("target/wasm32-wasip2/release/mandara_xenon_status.wasm");
    let temp = dest_dir.join("plugin.wasm.tmp");
    if copy(&built, &temp).is_err() {
        warn("The widget could not be copied into the plugins folder.");
        let _ = remove_file(&temp);
        return;
    }
    let dest_name = dest_dir.join("plugin.wasm");
    if rename(&temp, &dest_name).is_err() {
        let _ = remove_file(&temp);
        warn("The widget could not replace the deployed plugin.");
        return;
    }
    install_widget_manifest(&dest_dir);
    ok("The Mandara widget is updated in plugins-dev.");
}

/// The manifest the development folder holds next to the wasm, from the
/// repository copy. A manifest that cannot be copied leaves the widget on
/// its previous manifest, so the step warns instead of failing the install.
fn install_widget_manifest(dest_dir: &Path) {
    let source = repo_root().join("mandara/plugin.toml");
    let dest = dest_dir.join("plugin.toml");
    if let Err(error) = copy(&source, &dest) {
        warn(&format!(
            "The manifest was not copied into the plugins folder: {error}"
        ));
    }
}
