// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The context length a model on this machine holds.
//!
//! The weights folder speaks first: a converted folder carries the model
//! configuration, and the position count it names is what those weights were
//! built for. The catalog and the built-in table answer for a folder that
//! carries no configuration, which is most of the ones a download leaves
//! behind.

use crate::{
    config::Config,
    registry::{
        dir::model_dir,
        models::{ModelKey, ModelRegistry}
    },
    weights::Facts
};

/// The context length the model on this machine holds.
///
/// A folder that carries a model configuration answers with the position count
/// it names; every other folder falls through to the catalog and then to the
/// built-in table.
///
/// # Arguments
///
/// * `registry` — the model the length is for.
/// * `config` — the configuration, which names the folder the weights live in.
///
/// # Returns
///
/// The length the weights hold, or the length the catalog and the table name.
#[must_use]
pub fn held_context(registry: &ModelRegistry, config: &Config) -> Option<u64> {
    let key: ModelKey = registry.key;
    Facts::read(&model_dir(key, config), None)
        .context
        .or(registry.context)
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use super::*;

    fn config_in(root: &tempfile::TempDir) -> Config {
        Config {
            models_dir: Some(root.path().join("models").join("halogen")),
            ..Config::default()
        }
    }

    #[test]
    fn a_folder_that_names_no_configuration_answers_with_the_table() {
        let root = tempfile::tempdir().unwrap();
        let config = config_in(&root);
        let registry = ModelRegistry::from_key(ModelKey::Qwen4_35B);
        assert_eq!(held_context(&registry, &config), Some(1_048_576));
    }

    #[test]
    fn the_positions_the_weights_name_win_over_the_table() {
        let root = tempfile::tempdir().unwrap();
        let config = config_in(&root);
        let dir = model_dir(ModelKey::Qwen4_35B, &config);
        create_dir_all(&dir).unwrap();
        write(
            dir.join("config.json"),
            br#"{"max_position_embeddings": 524288}"#
        )
        .unwrap();
        let registry = ModelRegistry::from_key(ModelKey::Qwen4_35B);
        assert_eq!(held_context(&registry, &config), Some(524_288));
    }
}
