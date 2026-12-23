// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Loading config.env into a validated configuration.

use std::{env::var, path::Path};

use super::parse::{LinePolicy, parse_config_env};
use crate::{config::Config, error::AppResult};

/// Load config.env as pure data — never evaluated, never expanded.
/// Environment variables take precedence over file values.
///
/// This is the strict entry: an unknown key fails the whole load. Production
/// reads of the machine-level file use the tolerant loader instead; the strict
/// one answers when an invalid file must be refused rather than warned about.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_config(path: &Path) -> AppResult<Config> {
    load_config_with_env(path, |key| var(key).ok())
}

/// Load config.env with an explicit environment lookup.
///
/// The lookup decides which environment value wins over the file. It exists
/// so tests can supply their own environment instead of mutating the one the
/// whole process shares.
///
/// The environment wins over the file, so
/// `HALOGEN_REASONING_EFFORT=low xenon model use qwen` overrides the value the
/// setup wrote for this start.
///
/// # Arguments
///
/// * `path` — path of the config file.
/// * `lookup` — returns the environment value of a key, or `None` when the
///   environment does not carry it.
///
/// # Returns
///
/// The loaded configuration.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_config_with_env<F>(path: &Path, lookup: F) -> AppResult<Config>
where
    F: Fn(&str) -> Option<String>
{
    parse_config_env(path, lookup, LinePolicy::Fail)
}

/// Load config.env, warning about lines this build cannot use instead of
/// failing. The environment still wins over the file.
///
/// # Errors
///
/// Returns an error when the file cannot be read.
pub fn load_config_ignoring_unknown_keys(path: &Path) -> AppResult<Config> {
    parse_config_env(path, |key| var(key).ok(), LinePolicy::Skip)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::*;
    use crate::error::AppError;

    #[test]
    fn test_load_basic() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();
        let config = load_config(file.path()).unwrap();
        assert_eq!(config.bind_host, Some("127.0.0.1".to_string()));
        assert_eq!(config.port, Some(8731));
    }

    #[test]
    fn test_comment_and_empty_lines() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "# This is a comment").unwrap();
        writeln!(file).unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();
        let config = load_config(file.path()).unwrap();
        assert_eq!(config.port, Some(8731));
    }

    /// A temporary config file holding one port line.
    fn seeded_port_file() -> NamedTempFile {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();
        file
    }

    #[test]
    fn test_env_override_wins_over_file() {
        let file = seeded_port_file();
        let config = load_config_with_env(file.path(), |key| {
            if key == "PORT" {
                Some("9999".to_string())
            } else {
                None
            }
        })
        .unwrap();
        assert_eq!(config.port, Some(9999));
    }

    #[test]
    fn test_env_override_absent_keeps_file_value() {
        let file = seeded_port_file();
        let config = load_config_with_env(file.path(), |_| None).unwrap();
        assert_eq!(config.port, Some(8731));
    }

    #[test]
    fn test_reject_unknown_key() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "INVALID_KEY=value").unwrap();
        file.flush().unwrap();
        let result = load_config(file.path());
        assert!(matches!(result, Err(AppError::UnknownKey { .. })));
    }
}
