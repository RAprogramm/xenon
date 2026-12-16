// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The local install: build the release binary and put an independent copy
//! where the shell finds it.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::{
    dev::run_command,
    error::{AppError, AppResult},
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
    let Ok(dest_mtime) = std::fs::metadata(&dest).and_then(|meta| meta.modified()) else {
        return Some("not installed — `xenon dev install` puts it in ~/.local/bin".to_string());
    };

    let root = crate::dev::repo_root();
    let mut newest = None;
    newest_in(&root.join("src"), &mut newest);
    for file in ["Cargo.toml", "Cargo.lock"] {
        newest_touch(&root.join(file), &mut newest);
    }
    newest_touch(&root.join("target/release/xenon"), &mut newest);

    if newest.is_some_and(|mtime| mtime > dest_mtime) {
        Some("older than the repository — run `xenon dev install`".to_string())
    } else {
        None
    }
}

/// Track the newest modification time inside a directory tree.
fn newest_in(dir: &Path, newest: &mut Option<SystemTime>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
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
    if let Ok(mtime) = std::fs::metadata(path).and_then(|meta| meta.modified())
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
            message: "the release build failed".to_string(),
        });
    }

    let built = crate::dev::repo_root().join("target/release/xenon");
    let dest = installed_path();
    let dest_dir = dest.parent().map_or_else(
        || std::path::PathBuf::from("/"),
        std::path::Path::to_path_buf,
    );
    std::fs::create_dir_all(&dest_dir)?;
    let temp = dest_dir.join("xenon.tmp");

    std::fs::copy(&built, &temp)?;

    if let Err(error) = std::fs::rename(&temp, &dest) {
        let _ = std::fs::remove_file(&temp);
        return Err(AppError::Generic {
            message: format!("cannot install the binary into {}: {error}", dest.display()),
        });
    }

    crate::cli::output::ok(&format!(
        "xenon is in {} now. The build stays in target/release.",
        dest.display()
    ));
    Ok(())
}
