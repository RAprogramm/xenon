// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The local install: build the release binary and put an independent copy
//! where the shell finds it.

use crate::{
    dev::run_command,
    error::{AppError, AppResult}
};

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

    let built = crate::dev::repo_root().join("target/release/hfs");
    let dest_dir = dirs::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("/"))
        .join(".local/bin");
    std::fs::create_dir_all(&dest_dir)?;
    let dest = dest_dir.join("hfs");
    let temp = dest_dir.join("hfs.tmp");

    std::fs::copy(&built, &temp)?;

    if let Err(error) = std::fs::rename(&temp, &dest) {
        let _ = std::fs::remove_file(&temp);
        return Err(AppError::Generic {
            message: format!("cannot install the binary into {}: {error}", dest.display())
        });
    }

    crate::cli::output::ok(&format!(
        "hfs is in {} now. The build stays in target/release.",
        dest.display()
    ));
    Ok(())
}
