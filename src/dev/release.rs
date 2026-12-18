// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The release flow — bump the plugin version, regenerate the generated files,
//! and run the checks.

use std::path::PathBuf;

use serde_json::Value;

use crate::{
    dev::repo_root,
    error::{AppError, AppResult}
};

/// The version bump the caller asked for.
#[derive(Debug, Clone)]
pub enum Bump {
    /// Raise the patch number.
    Patch,
    /// Raise the minor number and reset the patch number.
    Minor,
    /// Raise the major number and reset the minor and patch numbers.
    Major,
    /// An exact version.
    Exact(String)
}

impl Bump {
    /// Read the bump from the command line.
    ///
    /// # Arguments
    ///
    /// * `value` — the text the caller passed.
    ///
    /// # Returns
    ///
    /// The requested bump, or an error for an unknown value.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn parse(value: &str) -> AppResult<Self> {
        match value {
            "patch" => Ok(Self::Patch),
            "minor" => Ok(Self::Minor),
            "major" => Ok(Self::Major),
            exact if is_exact_version(exact) => Ok(Self::Exact(exact.to_string())),
            _ => Err(AppError::Generic {
                message: format!("Unknown bump: {value}. Use patch, minor, major, or x.y.z.")
            })
        }
    }
}

/// Whether the text names an exact version: three numbers split by dots.
fn is_exact_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3 && parts.iter().all(|part| part.parse::<u64>().is_ok())
}

/// The plugin manifest path.
fn manifest_path() -> PathBuf {
    repo_root().join(".claude-plugin/plugin.json")
}

/// Read the current plugin version.
///
/// # Errors
///
/// Returns an error when the manifest cannot be read.
pub fn current_version() -> AppResult<String> {
    let path = manifest_path();
    let content = std::fs::read_to_string(&path)?;
    let manifest: Value = serde_json::from_str(&content).map_err(|error| AppError::Generic {
        message: format!("{} is not valid JSON: {error}", path.display())
    })?;

    manifest
        .get("version")
        .and_then(|value| value.as_str())
        .map(String::from)
        .ok_or_else(|| AppError::Generic {
            message: format!("{} has no version field.", path.display())
        })
}

/// Compute the next version.
///
/// # Arguments
///
/// * `current` — the version the manifest holds now.
/// * `bump` — the requested change.
///
/// # Returns
///
/// The new version.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn next_version(current: &str, bump: &Bump) -> AppResult<String> {
    if let Bump::Exact(exact) = bump {
        return Ok(exact.clone());
    }

    let mut parts = current
        .split('.')
        .map(|part| {
            part.parse::<u64>().map_err(|_| AppError::Generic {
                message: format!("cannot read the version: {current}")
            })
        })
        .collect::<AppResult<Vec<u64>>>()?;

    if parts.len() > 3 {
        return Err(AppError::Generic {
            message: format!("cannot read the version: {current} has more than three parts")
        });
    }

    while parts.len() < 3 {
        parts.push(0);
    }

    match bump {
        Bump::Patch => parts[2] += 1,
        Bump::Minor => {
            parts[1] += 1;
            parts[2] = 0;
        }
        Bump::Major => {
            parts[0] += 1;
            parts[1] = 0;
            parts[2] = 0;
        }
        Bump::Exact(_) => {}
    }

    Ok(format!("{}.{}.{}", parts[0], parts[1], parts[2]))
}

/// Put the version into the manifest object.
///
/// # Errors
///
/// Returns an error when the parsed manifest is not an object.
fn insert_version(manifest: &mut Value, version: &str) -> AppResult<()> {
    manifest
        .as_object_mut()
        .ok_or_else(|| AppError::Generic {
            message: "the plugin manifest is not a JSON object".to_string()
        })?
        .insert("version".to_string(), Value::String(version.to_string()));

    Ok(())
}

/// Write the new version into the plugin manifest.
fn write_version(version: &str) -> AppResult<()> {
    let path = manifest_path();
    let content = std::fs::read_to_string(&path)?;
    let mut manifest: Value =
        serde_json::from_str(&content).map_err(|error| AppError::Generic {
            message: format!("{} is not valid JSON: {error}", path.display())
        })?;

    insert_version(&mut manifest, version)?;

    let serialized =
        serde_json::to_string_pretty(&manifest).map_err(|error| AppError::Generic {
            message: format!("cannot serialize {}: {error}", path.display())
        })?;
    std::fs::write(&path, format!("{serialized}\n"))?;
    Ok(())
}

/// Bump the plugin version and regenerate the generated files.
///
/// # Arguments
///
/// * `bump` — the requested version change.
/// * `skip_checks` — skip the check run at the end.
///
/// # Returns
///
/// `Ok(true)` when the release step finished.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run(bump: &Bump, skip_checks: bool) -> AppResult<bool> {
    let current = current_version()?;
    let next = next_version(&current, bump)?;
    write_version(&next)?;

    crate::dev::readme::run(false)?;
    crate::dev::changelog::run()?;

    if !skip_checks {
        let passed = crate::dev::check::run(crate::dev::check::CheckOptions {
            full: false
        })?;
        if !passed {
            return Err(AppError::Generic {
                message: "the checks failed — the version was written, fix the failures first"
                    .to_string()
            });
        }
    }

    crate::cli::output::ok(&format!("The version went from {current} to {next}."));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Bump, insert_version, next_version};

    #[test]
    fn the_version_lands_in_the_manifest_object() {
        let mut manifest = json!({ "name": "halogen" });
        insert_version(&mut manifest, "1.2.3").expect("an object takes the version");
        assert_eq!(manifest["version"], "1.2.3");
    }

    #[test]
    fn a_manifest_that_is_not_an_object_is_refused() {
        let mut manifest = json!([]);
        assert!(insert_version(&mut manifest, "1.2.3").is_err());
    }

    #[test]
    fn three_numbers_make_an_exact_version() {
        assert!(matches!(Bump::parse("1.2.3"), Ok(Bump::Exact(text)) if text == "1.2.3"));
    }

    #[test]
    fn a_version_that_is_not_three_numbers_is_refused() {
        for value in ["1.2.x", "a.b.c", "1.2", "1.2.3.4", "1..3", ""] {
            assert!(Bump::parse(value).is_err(), "{value} is not a version");
        }
    }

    #[test]
    fn a_current_version_with_four_parts_is_refused() {
        for bump in [Bump::Patch, Bump::Minor, Bump::Major] {
            assert!(
                next_version("1.2.3.4", &bump).is_err(),
                "{bump:?} must not truncate 1.2.3.4"
            );
        }
    }
}
