// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Which checkpoint a deployment runs and what kind it is.

use std::path::PathBuf;

use super::constants::{CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2};
use crate::{
    config::Config,
    registry::{model_dir, models::ModelKey}
};

/// Get the weights directory for the main model.
#[must_use]
pub fn weights_dir(config: &Config) -> PathBuf {
    model_dir(ModelKey::Qwen, config)
}

/// Get the checkpoint base name for the current deployment.
#[must_use]
pub fn selected_checkpoint(config: &Config) -> String {
    if let Some(cp) = &config.halogen_checkpoint {
        return std::path::Path::new(cp)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
    }
    let dir = weights_dir(config);
    if dir.join(CHECKPOINT_FILE_LEGACY).exists() && !dir.join(CHECKPOINT_FILE_V2).exists() {
        CHECKPOINT_FILE_LEGACY.to_string()
    } else {
        CHECKPOINT_FILE_V2.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_selected_checkpoint_default() {
        let config = Config::default();
        assert_eq!(selected_checkpoint(&config), CHECKPOINT_FILE_V2);
    }
}
