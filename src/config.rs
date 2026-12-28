// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Configuration management for Halogen Flash.
//!
//! Handles `config.env` parsing, validation, environment variable precedence,
//! and machine-level fallback.
//! All flags match halogen-flash-server's FLAGS.md exactly.

use std::{
    env::{current_dir, var_os},
    fs::{copy, create_dir_all, metadata, read_dir, remove_file, set_permissions}
};
pub mod context;
pub mod fields;
pub mod images;
pub mod loader;
mod model;
pub mod search;
pub mod state;
pub mod validation;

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
/// from any folder. `XENON_CONFIG` names the file outright; without it the
/// machine-level `config.env` is the one source of truth, whatever folder the
/// command runs from.
#[must_use]
pub fn source_path() -> PathBuf {
    settings_file(var_os(SETTINGS_ENV).as_deref())
}

/// Resolve the settings file from the `XENON_CONFIG` value, when set.
///
/// Split from [`source_path`] so tests target the resolution without
/// mutating the environment the whole process shares.
fn settings_file(named: Option<&std::ffi::OsStr>) -> PathBuf {
    named
        .filter(|name| !name.is_empty())
        .map_or_else(config_fallback_path, |name| absolute(Path::new(name)))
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
        jiff::ZonedDateTime::now().strftime("%Y-%m-%d-%H-%M-%S"),
        uuid::Uuid::new_v4().simple()
    ));
    copy(path, &backup_path)?;
    trim_backups(&backup_dir)?;
    Ok(backup_path)
}

/// How many backup generations to keep.
const BACKUPS_KEPT: usize = 5;

/// Delete the oldest backups beyond the newest generations.
///
/// Every backup carries an API key, so the folder must not grow without
/// bound. The file names start with the moment of the copy, so sorting by
/// name sorts by age.
///
/// # Errors
///
/// Returns an error when the folder cannot be read or a stale file removed.
fn trim_backups(backup_dir: &Path) -> AppResult<()> {
    let mut backups: Vec<PathBuf> = read_dir(backup_dir)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "bak"))
        .collect();
    if backups.len() <= BACKUPS_KEPT {
        return Ok(());
    }
    backups.sort();
    for stale in backups.iter().take(backups.len() - BACKUPS_KEPT) {
        remove_file(stale)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir, metadata, read_dir, write};

    use super::*;

    #[test]
    fn the_machine_files_share_one_directory() {
        let base = base_config_dir();
        assert_eq!(base.file_name().unwrap(), "xenon");
        assert_eq!(config_fallback_path(), base.join("config.env"));
    }

    #[test]
    fn a_file_named_outright_wins_over_the_machine_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let named = dir.path().join("chosen.env");
        assert_eq!(settings_file(Some(named.as_os_str())), named);
        assert!(settings_file(Some(named.as_os_str())).is_absolute());
    }

    #[test]
    fn the_machine_file_is_the_home_when_nothing_claims_it() {
        assert_eq!(settings_file(None), config_fallback_path());
    }

    #[test]
    fn an_empty_name_leaves_the_choice_to_the_machine_file() {
        assert_eq!(
            settings_file(Some(std::ffi::OsStr::new(""))),
            config_fallback_path()
        );
    }

    #[test]
    fn every_answer_names_the_file_from_the_root() {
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
    fn the_backup_folder_keeps_only_the_newest_generations() {
        let dir = tempfile::TempDir::new().unwrap();
        let source = dir.path().join("config.env");
        write(&source, "PORT=8731\n").unwrap();
        let backup_dir = dir.path().join("backups");
        create_dir(&backup_dir).unwrap();
        for name in [
            "config.env-2026-01-01-00-00-01-a.bak",
            "config.env-2026-01-01-00-00-02-b.bak",
            "config.env-2026-01-01-00-00-03-c.bak",
            "config.env-2026-01-01-00-00-04-d.bak",
            "config.env-2026-01-01-00-00-05-e.bak",
            "config.env-2026-01-01-00-00-06-f.bak"
        ] {
            write(backup_dir.join(name), "old\n").unwrap();
        }
        trim_backups(&backup_dir).unwrap();
        let kept: Vec<String> = read_dir(&backup_dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(kept.len(), BACKUPS_KEPT);
        assert!(
            !backup_dir
                .join("config.env-2026-01-01-00-00-01-a.bak")
                .exists()
        );
        assert!(
            backup_dir
                .join("config.env-2026-01-01-00-00-06-f.bak")
                .exists()
        );
    }

    #[test]
    fn test_allowed_keys_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for key in fields::all_keys() {
            assert!(seen.insert(key), "duplicate key: {key}");
        }
    }
}
