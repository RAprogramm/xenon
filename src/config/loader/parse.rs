// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Strict KEY=value parsing of config.env lines.

use std::{collections::HashSet, fs, path::Path};

use crate::{
    cli::output::warn,
    config::{
        Config,
        fields::{all_keys, try_set_all}
    },
    error::{AppError, AppResult}
};

/// What the parser does with a line it cannot use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinePolicy {
    /// Stop and report the line as an error.
    Fail,
    /// Warn about the line and go on without it.
    Skip
}

/// A line the parser cannot use, and why.
pub enum LineProblem<'a> {
    /// The line is not a `KEY=value` assignment.
    NotAnAssignment,
    /// The name cannot be a variable name.
    InvalidName(&'a str),
    /// The key is not one this program knows.
    Unknown(&'a str)
}

/// Read one line of config.env.
///
/// # Arguments
///
/// * `line` — the line, already trimmed.
/// * `allowed` — the keys this program knows.
///
/// # Returns
///
/// The key and the value, or the problem that stopped the line.
///
/// # Errors
///
/// Returns the [`LineProblem`] that stopped the line.
pub fn parse_line<'a, S>(
    line: &'a str,
    allowed: &HashSet<&str, S>
) -> Result<(&'a str, &'a str), LineProblem<'a>>
where
    S: std::hash::BuildHasher
{
    let Some((key, value)) = line.split_once('=') else {
        return Err(LineProblem::NotAnAssignment);
    };
    let key = key.trim();
    if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || key.starts_with(|c: char| c.is_ascii_digit())
    {
        return Err(LineProblem::InvalidName(key));
    }
    let upper = key.to_ascii_uppercase();
    if !allowed.contains(key) && !allowed.contains(upper.as_str()) {
        return Err(LineProblem::Unknown(key));
    }
    Ok((key, value.trim()))
}

/// Read config.env in one pass.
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
/// * `policy` — what to do with a line the parser cannot use.
///
/// # Returns
///
/// The loaded configuration.
///
/// # Errors
///
/// Returns an error when the file cannot be read, or when a line cannot be
/// used and the policy is `LinePolicy::Fail`.
pub fn parse_config_env<F>(path: &Path, lookup: F, policy: LinePolicy) -> AppResult<Config>
where
    F: Fn(&str) -> Option<String>
{
    let content = fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::ConfigNotFound {
                path: path.display().to_string()
            }
        } else {
            AppError::from(e)
        }
    })?;
    let allowed: HashSet<&str> = all_keys().into_iter().collect();
    let path_text = path.display().to_string();
    let mut config = Config {
        source_path: Some(path.to_path_buf()),
        ..Config::default()
    };
    for (index, raw) in content.lines().enumerate() {
        let line_num = index + 1;
        let line = raw.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = match parse_line(line, &allowed) {
            Ok(pair) => pair,
            Err(problem) => match (problem, policy) {
                (LineProblem::NotAnAssignment, LinePolicy::Fail) => {
                    return Err(AppError::ConfigInvalid {
                        path:   path_text.clone(),
                        reason: format!("line {line_num}: expected KEY=value, got: {line}")
                    });
                }
                (LineProblem::InvalidName(name), LinePolicy::Fail) => {
                    return Err(AppError::ConfigInvalid {
                        path:   path_text.clone(),
                        reason: format!("line {line_num}: invalid variable name: {name}")
                    });
                }
                (LineProblem::Unknown(key), LinePolicy::Fail) => {
                    return Err(AppError::UnknownKey {
                        key: key.to_string()
                    });
                }
                (LineProblem::NotAnAssignment, LinePolicy::Skip) => {
                    warn(&format!(
                        "Line {line_num} of config.env is not KEY=value — it was left out."
                    ));
                    continue;
                }
                (LineProblem::InvalidName(name), LinePolicy::Skip) => {
                    warn(&format!(
                        "Line {line_num} of config.env names a setting that cannot exist: {name}"
                    ));
                    continue;
                }
                (LineProblem::Unknown(key), LinePolicy::Skip) => {
                    warn(&format!(
                        "Line {line_num} of config.env names a setting this program does not know: {key}"
                    ));
                    continue;
                }
            }
        };
        let effective = lookup(&key.to_ascii_uppercase())
            .filter(|env_value| !env_value.is_empty())
            .unwrap_or_else(|| value.to_string());
        if let Err(error) = try_set_all(
            &mut config,
            &key.to_ascii_uppercase(),
            &effective,
            &path_text
        ) {
            match policy {
                LinePolicy::Fail => return Err(error),
                LinePolicy::Skip => warn(&format!(
                    "Line {line_num} of config.env holds a value this key does not take — it was left out: {error}"
                ))
            }
        }
    }
    Ok(config)
}
