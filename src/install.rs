// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The local install: build the release binary and put an independent copy
//! where the shell finds it.
//!
//! When a binary is already installed, the previous version is kept beside it
//! as `xenon.prev` — one copy, replaced on every install — as the recovery
//! anchor of a bad build.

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
/// never leave it stale. When a binary is already installed, the previous
/// version is kept beside it as `xenon.prev` before the new one lands, so a
/// bad build always has a recovery anchor one file away. A first install
/// keeps nothing extra.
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
    place_binary(&built, &dest)?;
    ok(&format!("Xenon is in {} now.", dest.display()));
    install_widget();
    install_completions();
    Ok(())
}

/// Put the built binary at `dest`, keeping one copy of the previous binary.
///
/// Three steps, each crash-safe. The new binary lands in a temporary file
/// first, so a missing or unreadable build fails before anything on disk
/// moves. The previous binary, when one is installed, is then copied to
/// `<name>.prev` beside it through its own temporary file and rename. The new
/// binary finally replaces `dest` through a rename, the atomic swap the
/// install has always used. The previous binary therefore survives every
/// failure of the install, and no half binary ever sits at the install path.
/// A first install — no binary at `dest` yet — keeps no extra copy.
///
/// # Errors
///
/// Returns an error when the new binary cannot be staged, when the previous
/// copy cannot be made, or when the binary cannot be renamed into place.
fn place_binary(built: &Path, dest: &Path) -> AppResult<()> {
    let dest_dir = dest.parent().map_or_else(
        || std::path::PathBuf::from("/"),
        std::path::Path::to_path_buf
    );
    create_dir_all(&dest_dir)?;
    let temp = dest_dir.join("xenon.tmp");
    if let Err(error) = copy(built, &temp) {
        let _ = remove_file(&temp);
        return Err(AppError::Generic {
            message: format!("cannot stage the new binary: {error}")
        });
    }
    if dest.exists()
        && let Err(error) = retain_previous(dest, &dest_dir)
    {
        let _ = remove_file(&temp);
        return Err(error);
    }
    if let Err(error) = rename(&temp, dest) {
        let _ = remove_file(&temp);
        return Err(AppError::Generic {
            message: format!("cannot install the binary into {}: {error}", dest.display())
        });
    }
    Ok(())
}

/// Keep one copy of the installed binary as `<name>.prev` beside it.
///
/// The copy lands through a temporary file and a rename, so a crash never
/// leaves a half previous copy and never destroys the previous binary before
/// the new one is staged. Only called when a binary is already installed, so
/// a first install keeps nothing.
///
/// # Errors
///
/// Returns an error when the previous binary cannot be copied or renamed into
/// the retained place.
fn retain_previous(dest: &Path, dest_dir: &Path) -> AppResult<()> {
    let name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("xenon");
    let prev = dest_dir.join(format!("{name}.prev"));
    let temp = dest_dir.join(format!("{name}.prev.tmp"));
    if let Err(error) = copy(dest, &temp) {
        let _ = remove_file(&temp);
        return Err(AppError::Generic {
            message: format!(
                "cannot keep the previous binary as {}: {error}",
                prev.display()
            )
        });
    }
    if let Err(error) = rename(&temp, &prev) {
        let _ = remove_file(&temp);
        return Err(AppError::Generic {
            message: format!(
                "cannot keep the previous binary as {}: {error}",
                prev.display()
            )
        });
    }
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

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, read, write};

    use super::*;

    /// A fresh bin folder with the built binary and an installed binary.
    fn sandbox() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::TempDir::new().unwrap();
        let bin = dir.path().join("bin");
        let dest = bin.join("xenon");
        create_dir_all(&bin).unwrap();
        (dir, dest, bin)
    }

    #[test]
    fn a_first_install_keeps_no_previous_copy() {
        let (dir, dest, bin) = sandbox();
        let built = dir.path().join("xenon-built");
        write(&built, b"new").unwrap();
        place_binary(&built, &dest).unwrap();
        assert_eq!(read(&dest).unwrap(), b"new");
        assert!(
            !bin.join("xenon.prev").exists(),
            "a first install keeps no anchor"
        );
        assert!(
            !bin.join("xenon.tmp").exists(),
            "the staging file is renamed away"
        );
    }

    #[test]
    fn a_replacement_keeps_the_previous_binary() {
        let (dir, dest, bin) = sandbox();
        write(&dest, b"old").unwrap();
        let built = dir.path().join("xenon-built");
        write(&built, b"new").unwrap();
        place_binary(&built, &dest).unwrap();
        assert_eq!(read(&dest).unwrap(), b"new");
        assert_eq!(read(bin.join("xenon.prev")).unwrap(), b"old");
        assert!(
            !bin.join("xenon.tmp").exists(),
            "the staging file is renamed away"
        );
        assert!(
            !bin.join("xenon.prev.tmp").exists(),
            "the anchor staging file is renamed away"
        );
    }

    #[test]
    fn the_kept_copy_is_replaced_on_the_next_install() {
        let (_dir, dest, bin) = sandbox();
        write(&dest, b"second").unwrap();
        write(bin.join("xenon.prev"), b"first").unwrap();
        let built = bin.join("xenon-built");
        write(&built, b"third").unwrap();
        place_binary(&built, &dest).unwrap();
        assert_eq!(read(&dest).unwrap(), b"third");
        assert_eq!(
            read(bin.join("xenon.prev")).unwrap(),
            b"second",
            "one copy is kept: the newest previous binary"
        );
    }

    #[test]
    fn a_missing_build_leaves_the_installed_binary_and_the_copy_untouched() {
        let (dir, dest, bin) = sandbox();
        write(&dest, b"old").unwrap();
        write(bin.join("xenon.prev"), b"anchor").unwrap();
        let missing = dir.path().join("no-such-build");
        assert!(
            place_binary(&missing, &dest).is_err(),
            "the install fails over a missing build"
        );
        assert_eq!(read(&dest).unwrap(), b"old");
        assert_eq!(
            read(bin.join("xenon.prev")).unwrap(),
            b"anchor",
            "the failed install never reaches the anchor step"
        );
        assert!(
            !bin.join("xenon.tmp").exists(),
            "no staging file is left behind"
        );
        assert!(
            !bin.join("xenon.prev.tmp").exists(),
            "no anchor staging file is left behind"
        );
    }
}
