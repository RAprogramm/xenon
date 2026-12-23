// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The release flow — bump the plugin version, regenerate the generated files,
//! and run the checks.

use std::{
    fs::{read_dir, read_to_string, write},
    path::PathBuf
};

use serde_json::Value;

use crate::{
    cli::output::{hint, ok},
    dev::{
        changelog::run_tagged, check::run as check_run, git_output, readme::run as readme_run,
        repo_root
    },
    error::{AppError, AppResult}
};

/// The version bump the caller asked for.
#[derive(Debug, Clone)]
pub enum Bump {
    /// Derive the change from the commits since the last tag.
    Auto,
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
            "auto" => Ok(Self::Auto),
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

/// The bump the commit subjects since the last tag ask for.
///
/// A breaking change (`feat!` or a `BREAKING CHANGE` footer) raises the
/// major, a feature raises the minor, everything else raises the patch.
#[must_use]
pub fn classify_bump(subjects: &[&str]) -> Bump {
    let breaking = subjects
        .iter()
        .any(|subject| subject.starts_with("feat!") || subject.contains("BREAKING CHANGE"));
    let feature = subjects.iter().any(|subject| subject.starts_with("feat"));
    if breaking {
        Bump::Major
    } else if feature {
        Bump::Minor
    } else {
        Bump::Patch
    }
}

/// The version the last `v*` tag holds, `None` when the repo has none.
///
/// # Errors
///
/// Returns an error when git cannot be run.
pub fn tagged_version() -> AppResult<Option<String>> {
    let (listed, tags) = git_output(&["tag", "-l", "v*", "--sort=-v:refname"])?;
    if !listed {
        return Err(AppError::Generic {
            message: "git could not list the tags".to_string()
        });
    }
    let tag = tags.lines().next().unwrap_or("").trim();
    if tag.is_empty() {
        return Ok(None);
    }
    Ok(Some(tag.trim_start_matches('v').to_string()))
}

/// The version to release: the tag the commits grew from.
///
/// # Errors
///
/// Returns an error when git cannot be run or no tag exists to grow from.
pub fn auto_version() -> AppResult<String> {
    let Some(current) = tagged_version()? else {
        return Err(AppError::Generic {
            message: "no v* tag exists: pass an exact version for the first release".to_string()
        });
    };
    let (_, subjects) = git_output(&["log", &format!("v{current}..HEAD"), "--pretty=%s"])?;
    let subjects: Vec<&str> = subjects.lines().collect();
    let bump = classify_bump(&subjects);
    next_version(&current, &bump)
}

/// Write the version into every crate manifest of the repository.
///
/// The `[package]` section of each manifest carries its own `version`;
/// dependency lines are never touched.
///
/// # Errors
///
/// Returns an error when a manifest cannot be read or written.
pub fn write_cargo_versions(version: &str) -> AppResult<usize> {
    let root = repo_root();
    let mut manifests = vec![root.join("Cargo.toml")];
    let crates_dir = root.join("crates");
    let members = read_dir(&crates_dir).map_err(|error| AppError::Generic {
        message: format!("cannot read {}: {error}", crates_dir.display())
    })?;
    for member in members.flatten() {
        let manifest = member.path().join("Cargo.toml");
        if manifest.is_file() {
            manifests.push(manifest);
        }
    }
    if root.join("mandara/Cargo.toml").is_file() {
        manifests.push(root.join("mandara/Cargo.toml"));
    }
    let mut written = 0;
    for manifest in manifests {
        if bump_package_version(&manifest, version)? {
            written += 1;
        }
    }
    Ok(written)
}

/// Point the `[package]` version of one manifest at `version`.
///
/// # Returns
///
/// `Ok(true)` when the manifest carries a package version and was written.
fn bump_package_version(manifest: &std::path::Path, version: &str) -> AppResult<bool> {
    let content = read_to_string(manifest)?;
    let mut section = false;
    let mut rows: Vec<String> = Vec::new();
    let mut changed = false;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            section = trimmed == "[package]";
        }
        if section && trimmed.starts_with("version =") {
            rows.push(format!("version = \"{version}\""));
            changed = true;
        } else {
            rows.push(line.to_string());
        }
    }
    if !changed {
        return Ok(false);
    }
    let mut out = rows.join("\n");
    if content.ends_with('\n') {
        out.push('\n');
    }
    write(manifest, out)?;
    Ok(true)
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
    let content = read_to_string(&path)?;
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
        Bump::Auto => {
            return Err(AppError::Generic {
                message: "auto resolves against the git tags, not the manifest".to_string()
            });
        }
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
    Ok(format!(
        "{major}.{minor}.{patch}",
        major = parts[0],
        minor = parts[1],
        patch = parts[2]
    ))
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
    let content = read_to_string(&path)?;
    let mut manifest: Value =
        serde_json::from_str(&content).map_err(|error| AppError::Generic {
            message: format!("{} is not valid JSON: {error}", path.display())
        })?;
    insert_version(&mut manifest, version)?;
    let serialized =
        serde_json::to_string_pretty(&manifest).map_err(|error| AppError::Generic {
            message: format!("cannot serialize {}: {error}", path.display())
        })?;
    write(&path, format!("{serialized}\n"))?;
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
    let next = match bump {
        Bump::Auto => auto_version()?,
        change => {
            let current = current_version()?;
            next_version(&current, change)?
        }
    };
    write_version(&next)?;
    let manifests = write_cargo_versions(&next)?;
    readme_run(false)?;
    run_tagged(Some(&format!("v{next}")))?;
    if !skip_checks {
        let report = check_run(crate::dev::check::CheckOptions {
            full: false
        })?;
        if !report.passed() {
            return Err(AppError::Generic {
                message: "the checks failed — the version was written, fix the failures first"
                    .to_string()
            });
        }
    }
    ok(&format!(
        "The version went to {next}: the plugin manifest and {manifests} crate manifests were          written."
    ));
    hint(&format!(
        "Next: commit the release, then `git tag v{next}` pins the changelog section"
    ));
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
    fn the_commits_pick_the_bump() {
        use super::classify_bump;
        assert!(matches!(
            classify_bump(&["feat: add the release command"]),
            Bump::Minor
        ));
        assert!(matches!(
            classify_bump(&["fix: draw absent readings muted"]),
            Bump::Patch
        ));
        assert!(matches!(
            classify_bump(&["feat!: drop the old flags", "fix: small"]),
            Bump::Major
        ));
        assert!(matches!(
            classify_bump(&["fix: one", "chore: two"]),
            Bump::Patch
        ));
        assert!(matches!(classify_bump(&[]), Bump::Patch));
        assert!(matches!(
            classify_bump(&["refactor: split the panels"]),
            Bump::Patch
        ));
    }

    #[test]
    fn auto_is_a_known_bump() {
        assert!(matches!(Bump::parse("auto"), Ok(Bump::Auto)));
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
