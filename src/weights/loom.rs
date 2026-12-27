// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The Loom program package a checkpoint names.

use std::{
    fs::read_to_string,
    path::{Path, PathBuf}
};

use crate::{
    config::Config,
    error::{AppError, AppResult}
};

/// The file every Loom program package holds.
const PACKAGE_MANIFEST: &str = "model.json";

/// The path the package folder mounts at inside the server.
pub const PACKAGE_MOUNT: &str = "/models/package";

/// The Loom package folder the checkpoint names, when it names one.
///
/// A checkpoint that is a folder holding `model.json` is a Loom program
/// package: the server compiles and runs the program from the folder and
/// downloads, converts, and measures nothing for it. Every other
/// checkpoint takes the usual paths.
#[must_use]
pub fn loom_package_dir(config: &Config) -> Option<PathBuf> {
    let named = config.halogen_checkpoint.as_deref()?.trim();
    if named.is_empty() {
        return None;
    }
    let dir = Path::new(named);
    (dir.is_dir() && dir.join(PACKAGE_MANIFEST).is_file()).then(|| dir.to_path_buf())
}

/// The model id the package's own manifest names, when it names one.
///
/// The manifest carries the id under `model.id`; a top-level `id` stands
/// in when the package holds no nested one. The answer is the trimmed id,
/// or `None` when the manifest is missing, unreadable, or names none.
#[must_use]
pub fn loom_package_id(package: &Path) -> Option<String> {
    let text = read_to_string(package.join(PACKAGE_MANIFEST)).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).ok()?;
    let id = manifest
        .pointer("/model/id")
        .or_else(|| manifest.get("id"))
        .and_then(serde_json::Value::as_str)?
        .trim();
    (!id.is_empty()).then(|| id.to_string())
}

/// The name the package serves under: the configured id first, then the id
/// the manifest names, then the folder's name.
#[must_use]
pub fn loom_package_name(config: &Config, package: &Path) -> String {
    if let Some(id) = config
        .halogen_model_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        return id.to_string();
    }
    if let Some(id) = loom_package_id(package) {
        return id;
    }
    package.file_name().map_or_else(
        || package.display().to_string(),
        |name| name.to_string_lossy().into_owned()
    )
}

/// Refuse a package that names no model id and no `HALOGEN_MODEL_ID`.
///
/// Halogen Flash stops its start when a package carries no usable id and
/// `HALOGEN_MODEL_ID` names none either, so the refusal prints here,
/// before the container runs, with the setting that answers it.
///
/// # Errors
///
/// Returns the refusal when the package names no id and the
/// configuration names none either.
pub fn refuse_package_without_id(config: &Config, package: &Path) -> AppResult<()> {
    if loom_package_id(package).is_some() || config.halogen_model_id.is_some() {
        return Ok(());
    }
    Err(AppError::Generic {
        message: format!(
            "The Loom package {} names no model id, so Halogen Flash refuses to start. \
             Set HALOGEN_MODEL_ID in config.env to the name the server should answer as.",
            package.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::*;

    /// A package folder holding the manifest text given.
    fn package_with(manifest: &str) -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join(PACKAGE_MANIFEST), manifest).expect("the manifest");
        dir
    }

    #[test]
    fn a_folder_holding_the_manifest_is_a_package() {
        let dir = package_with("{}");
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        assert_eq!(loom_package_dir(&config), Some(dir.path().to_path_buf()));
    }

    #[test]
    fn a_checkpoint_name_is_not_a_package() {
        let config = Config {
            halogen_checkpoint: Some("qwen38-flash-next-v2.hgn".to_string()),
            ..Config::default()
        };
        assert_eq!(loom_package_dir(&config), None);
    }

    #[test]
    fn a_folder_without_the_manifest_is_not_a_package() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        assert_eq!(loom_package_dir(&config), None);
    }

    #[test]
    fn the_manifest_names_the_model_id() {
        let dir = package_with(r#"{"model": {"id": "my-program"}}"#);
        assert_eq!(loom_package_id(dir.path()).as_deref(), Some("my-program"));
    }

    #[test]
    fn a_top_level_id_stands_in() {
        let dir = package_with(r#"{"id": "flat-program"}"#);
        assert_eq!(loom_package_id(dir.path()).as_deref(), Some("flat-program"));
    }

    #[test]
    fn a_manifest_without_an_id_names_none() {
        let dir = package_with(r#"{"model": {}}"#);
        assert_eq!(loom_package_id(dir.path()), None);
        let blank = package_with(r#"{"model": {"id": "   "}}"#);
        assert_eq!(loom_package_id(blank.path()), None);
        let broken = package_with("not json");
        assert_eq!(loom_package_id(broken.path()), None);
    }

    #[test]
    fn a_package_without_an_id_is_refused_with_the_setting_that_answers() {
        let dir = package_with("{}");
        let error = refuse_package_without_id(&Config::default(), dir.path())
            .expect_err("no id and no setting");
        let message = error.to_string();
        assert!(message.contains("HALOGEN_MODEL_ID"), "{message}");
        assert!(message.contains("config.env"), "{message}");
        assert!(
            message.contains(&dir.path().display().to_string()),
            "{message}"
        );
    }

    #[test]
    fn a_configured_model_id_answers_the_refusal() {
        let dir = package_with("{}");
        let config = Config {
            halogen_model_id: Some("named".to_string()),
            ..Config::default()
        };
        refuse_package_without_id(&config, dir.path()).expect("the setting answers");
    }

    #[test]
    fn a_package_that_names_its_id_needs_no_setting() {
        let dir = package_with(r#"{"model": {"id": "x"}}"#);
        refuse_package_without_id(&Config::default(), dir.path()).expect("the manifest answers");
    }

    #[test]
    fn the_served_name_follows_the_order_the_settings_set() {
        let dir = package_with(r#"{"model": {"id": "manifest-id"}}"#);
        assert_eq!(
            loom_package_name(&Config::default(), dir.path()),
            "manifest-id"
        );
        let config = Config {
            halogen_model_id: Some("named-id".to_string()),
            ..Config::default()
        };
        assert_eq!(loom_package_name(&config, dir.path()), "named-id");
    }
}
