// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Strict KEY=value parsing of config.env lines.

use std::{
    collections::{HashMap, HashSet},
    path::Path
};

use crate::{
    cli::output::warn,
    config::{
        Config,
        fields::{all_keys, try_set_all}
    },
    error::{AppError, AppResult}
};

/// What one duplicate line does to the value an earlier line set.
///
/// A duplicate key shadows the value above it, and a shadowed setting is the
/// kind of mistake nothing notices: the file looks right, the server runs
/// with the other value. The reader calls the pair out instead.
fn duplicate_problem(
    key: &str,
    first_line: usize,
    line_num: usize,
    policy: LinePolicy,
    path_text: &str
) -> AppResult<()> {
    match policy {
        LinePolicy::Fail => Err(AppError::ConfigInvalid {
            path:   path_text.to_string(),
            reason: format!(
                "line {line_num}: {key} is set again; line {first_line} already sets it"
            )
        }),
        LinePolicy::Skip => {
            warn(&format!(
                "Line {line_num} of config.env sets {key} again — line {first_line} already \
                 set it, this value wins."
            ));
            Ok(())
        }
    }
}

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
    let content = super::read_env_file(path)?;
    let allowed: HashSet<&str> = all_keys().into_iter().collect();
    let path_text = path.display().to_string();
    let mut config = Config {
        source_path: Some(path.to_path_buf()),
        ..Config::default()
    };
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut overridden: HashSet<String> = HashSet::new();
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
        let upper = key.to_ascii_uppercase();
        if let Some(first_line) = seen.insert(upper.clone(), line_num) {
            duplicate_problem(&upper, first_line, line_num, policy, &path_text)?;
        }
        let env_value = lookup(&upper).filter(|env_value| !env_value.is_empty());
        if env_value.is_some() {
            overridden.insert(upper.clone());
        }
        let effective = env_value.unwrap_or_else(|| value.to_string());
        apply_value(
            &mut config,
            &upper,
            &effective,
            &path_text,
            Some(line_num),
            policy
        )?;
    }
    for key in all_keys() {
        if overridden.contains(key) {
            continue;
        }
        if let Some(value) = lookup(key).filter(|env_value| !env_value.is_empty()) {
            apply_value(&mut config, key, &value, &path_text, None, policy)?;
        }
    }
    Ok(config)
}

/// Set one value on the configuration, honoring the line policy.
fn apply_value(
    config: &mut Config,
    key: &str,
    value: &str,
    path_text: &str,
    line_num: Option<usize>,
    policy: LinePolicy
) -> AppResult<()> {
    if let Err(error) = try_set_all(config, key, value, path_text) {
        match policy {
            LinePolicy::Fail => return Err(error),
            LinePolicy::Skip => warn(&line_num.map_or_else(
                || format!(
                    "Environment variable {key} holds a value this key does not take — it was left out: {error}"
                ),
                |line_num| format!(
                    "Line {line_num} of config.env holds a value this key does not take — it was left out: {error}"
                )
            ))
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::*;

    /// A two-line file where the second line shadows the first.
    fn shadowed_file() -> NamedTempFile {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "PORT=8731").unwrap();
        writeln!(file, "port=9000").unwrap();
        file.flush().unwrap();
        file
    }

    #[test]
    fn a_duplicate_key_fails_the_strict_read() {
        let file = shadowed_file();
        let result = parse_config_env(file.path(), |_| None, LinePolicy::Fail);
        assert!(
            matches!(result, Err(AppError::ConfigInvalid { reason, .. }) if reason.contains("line 2: PORT is set again"))
        );
    }

    #[test]
    fn a_duplicate_key_warns_and_the_last_value_wins() {
        let file = shadowed_file();
        let config = parse_config_env(file.path(), |_| None, LinePolicy::Skip).unwrap();
        assert_eq!(config.port, Some(9000));
    }

    #[test]
    fn an_env_override_wins_even_when_the_key_is_absent_from_the_file() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        file.flush().unwrap();
        let config = parse_config_env(
            file.path(),
            |key| (key == "PORT").then(|| "9999".to_string()),
            LinePolicy::Fail
        )
        .unwrap();
        assert_eq!(config.bind_host.as_deref(), Some("127.0.0.1"));
        assert_eq!(config.port, Some(9999));
    }

    #[test]
    fn distinct_keys_stay_ignorant_of_each_other() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "PORT=8731").unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        file.flush().unwrap();
        let config = parse_config_env(file.path(), |_| None, LinePolicy::Fail).unwrap();
        assert_eq!(config.port, Some(8731));
        assert_eq!(config.bind_host.as_deref(), Some("127.0.0.1"));
    }
}
