// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Configuration management for Halogen Flash.
//!
//! Handles `config.env` parsing, validation, environment variable precedence,
//! and machine-level fallback.
//! All flags match halogen-flash-server's FLAGS.md exactly.

use std::{
    env::{current_dir, var_os},
    fs::{copy, create_dir_all, metadata, set_permissions}
};
pub mod fields;
pub mod images;
pub mod loader;
mod model;
pub mod search;
pub mod state;

use std::path::{Path, PathBuf};

pub use model::Config;

use crate::error::{AppError, AppResult};

/// The directory that holds the machine-level files of this tool.
#[must_use]
pub fn base_config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("~/.config"))
        .join("xenon")
}

/// Machine-level config fallback path.
#[must_use]
pub fn config_fallback_path() -> PathBuf {
    base_config_dir().join("config.env")
}

/// The machine's settings, when they exist and parse.
///
/// The commands that work without a configured machine call this
/// best-effort: `None` means there is nothing to read, and the caller stays
/// silent.
#[must_use]
pub fn load_machine_settings() -> Option<Config> {
    let path = source_path();
    path.exists()
        .then(|| Config::load_ignoring_unknown_keys(&path).ok())
        .flatten()
}

/// The environment variable that names the settings file outright.
pub const SETTINGS_ENV: &str = "XENON_CONFIG";

/// The file the settings are read from and written to.
///
/// The answer is always absolute, so every message names a file that opens
/// from any folder.
#[must_use]
pub fn source_path() -> PathBuf {
    let named = var_os(SETTINGS_ENV).filter(|name| !name.is_empty());
    pick_settings(
        named.as_ref().map(Path::new),
        Path::new("config.env"),
        &config_fallback_path()
    )
}

/// Choose between the three places the settings file can live.
///
/// `named` points at a file outright and is taken as given, whether or not it
/// exists yet. `local` wins when one is kept in the working directory, so a
/// checkout that carries its own settings keeps using them. `machine` is the
/// home the settings go to when nothing else claims them.
fn pick_settings(named: Option<&Path>, local: &Path, machine: &Path) -> PathBuf {
    if let Some(path) = named {
        return absolute(path);
    }
    if local.exists() {
        return absolute(local);
    }
    absolute(machine)
}

/// The same path seen from the root of the filesystem.
///
/// A path that does not exist yet keeps its shape under the working directory,
/// so a file about to be created is named exactly as it was given.
fn absolute(path: &Path) -> PathBuf {
    if let Ok(resolved) = path.canonicalize() {
        return resolved;
    }
    if path.is_absolute() {
        return path.to_path_buf();
    }
    current_dir().map_or_else(|_| path.to_path_buf(), |dir| dir.join(path))
}

/// Restrict a path to its owner: 0o700 for a directory, 0o600 for a file.
///
/// # Arguments
///
/// * `path` — the file or the directory to restrict.
///
/// # Errors
///
/// Returns an error when the permissions cannot be read or set.
pub(crate) fn set_private_permissions(path: &Path) -> AppResult<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = metadata(path)?.permissions();
        perms.set_mode(if path.is_dir() { 0o700 } else { 0o600 });
        set_permissions(path, perms)?;
    }
    Ok(())
}

/// Copy a configuration file into the `backups` folder next to it.
///
/// The folder is private to its owner, and the file name carries the moment
/// of the copy, so repeated rewrites keep every generation of the file.
///
/// # Arguments
///
/// * `path` — the file to back up.
///
/// # Returns
///
/// The path of the backup.
///
/// # Errors
///
/// Returns an error when the folder or the copy fails.
pub(crate) fn backup_config_file(path: &Path) -> AppResult<PathBuf> {
    let backup_dir = path
        .parent()
        .ok_or_else(|| AppError::ConfigInvalid {
            path:   path.display().to_string(),
            reason: "no parent directory".to_string()
        })?
        .join("backups");
    create_dir_all(&backup_dir)?;
    set_private_permissions(&backup_dir)?;
    let backup_path = backup_dir.join(format!(
        "config.env-{}-{}.bak",
        chrono::Local::now().format("%Y-%m-%d-%H-%M-%S"),
        uuid::Uuid::new_v4().simple()
    ));
    copy(path, &backup_path)?;
    Ok(backup_path)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{metadata, write},
        io::Write
    };

    use tempfile::NamedTempFile;

    use super::*;

    #[test]
    fn the_machine_files_share_one_directory() {
        let base = base_config_dir();
        assert_eq!(base.file_name().unwrap(), "xenon");
        assert_eq!(config_fallback_path(), base.join("config.env"));
    }

    #[test]
    fn a_file_named_outright_wins_over_every_folder() {
        let dir = tempfile::TempDir::new().unwrap();
        let named = dir.path().join("chosen.env");
        let local = dir.path().join("config.env");
        let machine = dir.path().join("machine.env");
        write(&local, "PORT=8731\n").unwrap();
        assert_eq!(pick_settings(Some(&named), &local, &machine), named);
    }

    #[test]
    fn a_file_kept_in_the_folder_wins_over_the_machine() {
        let dir = tempfile::TempDir::new().unwrap();
        let local = dir.path().join("config.env");
        let machine = dir.path().join("machine.env");
        write(&local, "PORT=8731\n").unwrap();
        assert_eq!(pick_settings(None, &local, &machine), local);
    }

    #[test]
    fn the_machine_file_is_the_home_when_nothing_claims_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let local = dir.path().join("config.env");
        let machine = dir.path().join("machine.env");
        assert_eq!(pick_settings(None, &local, &machine), machine);
    }

    #[test]
    fn every_answer_names_the_file_from_the_root() {
        let dir = tempfile::TempDir::new().unwrap();
        let named = dir.path().join("chosen.env");
        let answer = pick_settings(
            Some(&named),
            Path::new("config.env"),
            &config_fallback_path()
        );
        assert_eq!(answer, named);
        assert!(answer.is_absolute());
        assert!(absolute(Path::new("config.env")).is_absolute());
        assert!(absolute(Path::new("/nowhere/machine.env")).is_absolute());
    }

    #[cfg(unix)]
    #[test]
    fn a_private_path_keeps_only_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::TempDir::new().unwrap();
        let dir = temp.path();
        let file = dir.join("state.env");
        write(&file, "LAST_MODEL=qwen3.8\n").unwrap();
        set_private_permissions(&file).unwrap();
        set_private_permissions(dir).unwrap();
        let mode = |path: &Path| metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(dir), 0o700);
    }

    #[test]
    fn test_allowed_keys_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for key in fields::all_keys() {
            assert!(seen.insert(key), "duplicate key: {key}");
        }
    }

    #[test]
    fn test_env_override() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();
        let config = loader::load_config_with_env(file.path(), |key| {
            if key == "PORT" {
                Some("9999".to_string())
            } else {
                None
            }
        })
        .unwrap();
        assert_eq!(config.port, Some(9999));
    }
}
