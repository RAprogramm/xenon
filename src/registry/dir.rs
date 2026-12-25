// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Model folders on disk — home-relative paths and the `MODELS_DIR` setting.

use std::path::PathBuf;

use crate::{config::Config, registry::models::ModelKey};

/// Get the home directory, falling back to "/" if unavailable, joined with
/// `rel`.
fn home_relative(rel: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("/"))
        .join(rel)
}

/// The folder every model folder sits in.
///
/// `MODELS_DIR` names the folder of the main model, so the parent of the
/// setting is the root the other models join. Without the setting, or with
/// a setting that names no folder, the root is the home `models/halogen`
/// folder.
pub(super) fn models_root(config: &Config) -> PathBuf {
    let named = config.resolved_string("MODELS_DIR", "MODELS_DIR", "");
    if named.is_empty() {
        return home_relative("models/halogen");
    }
    let named_path = PathBuf::from(&named);
    if let Some(parent) = named_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        return parent.to_path_buf();
    }
    home_relative("models/halogen")
}

/// Get the model directory for a given model key.
///
/// `MODELS_DIR` names the folder of the main model, the one the container
/// mounts at `/models`. Every other model keeps a folder of its own next to
/// it, so one setting moves the weights of all of them. Without the setting
/// every folder sits under the home directory.
#[must_use]
pub fn model_dir(key: ModelKey, config: &Config) -> PathBuf {
    let named = config.resolved_string("MODELS_DIR", "MODELS_DIR", "");
    if key == ModelKey::Qwen && !named.is_empty() {
        return PathBuf::from(named);
    }
    models_root(config).join(key.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn test_model_dir_qwen() {
        let config = Config::default();
        let dir = model_dir(ModelKey::Qwen, &config);
        assert!(dir.to_string_lossy().contains("models/halogen/qwen"));
    }

    #[test]
    fn models_dir_moves_every_model_with_it() {
        let config = Config {
            models_dir: Some("/big/disk/weights/qwen".into()),
            ..Config::default()
        };
        assert_eq!(
            model_dir(ModelKey::Qwen, &config).display().to_string(),
            "/big/disk/weights/qwen"
        );
        assert_eq!(
            model_dir(ModelKey::Inkling, &config).display().to_string(),
            "/big/disk/weights/inkling"
        );
        assert_eq!(
            model_dir(ModelKey::Qwen27B, &config).display().to_string(),
            "/big/disk/weights/qwen27b"
        );
    }

    #[test]
    fn test_model_dir_inkling() {
        let config = Config::default();
        let dir = model_dir(ModelKey::Inkling, &config);
        assert!(dir.to_string_lossy().contains("models/halogen/inkling"));
    }

    #[test]
    fn test_model_dir_flint() {
        let config = Config::default();
        let dir = model_dir(ModelKey::Flint, &config);
        assert!(dir.to_string_lossy().contains("models/halogen/flint"));
    }
}
