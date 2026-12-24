// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The files the version lands in: the plugin manifest that names the release
//! and the crate manifests of the workspace.

use std::{
    fs::{read_dir, read_to_string, write},
    path::PathBuf
};

use serde_json::Value;

use crate::{
    dev::repo_root,
    error::{AppError, AppResult}
};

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
///
/// # Errors
///
/// Returns an error when the manifest cannot be read or written.
pub fn write_version(version: &str) -> AppResult<()> {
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::insert_version;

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
}
