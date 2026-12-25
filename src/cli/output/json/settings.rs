// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The settings documents: the config list and the preset list.
//!
//! The config values carry the same masking the table prints: a key that
//! names a secret never leaves the machine in the clear.

use serde_json::{Value, json};

use super::{cut_fields, list_document, take_limit};
use crate::{
    cli::handlers::config::masked,
    config::{Config, fields},
    preset::Preset
};

/// The document the `config list` command prints with `--json`.
///
/// The total counts every key the settings carry, before the limit cut the
/// items.
#[must_use]
pub fn config_list_document(config: &Config, limit: Option<usize>, selected: &[String]) -> Value {
    let mut items: Vec<Value> = fields::all_keys()
        .iter()
        .map(|key| {
            let value = fields::try_get_all(config, key).unwrap_or_else(|| "—".to_string());
            json!({ "key": key, "value": masked(key, &value) })
        })
        .collect();
    let total = items.len();
    cut_fields(&mut items, selected);
    let items = take_limit(items, limit);
    list_document(&items, total)
}

/// The document the `preset list` command prints with `--json`.
///
/// The presets that do not parse stay out of the document; the command warns
/// about them on stderr.
#[must_use]
pub fn preset_list_document(
    active: Option<&str>,
    presets: &[(String, Preset)],
    limit: Option<usize>
) -> Value {
    let items: Vec<Value> = presets
        .iter()
        .map(|(name, prof)| {
            json!({
                "name": name,
                "model": prof.model.key,
                "context": prof.model.ctx,
                "active": active.is_some_and(|active| active == name)
            })
        })
        .collect();
    let total = items.len();
    let items = take_limit(items, limit);
    list_document(&items, total)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::preset_list_document;
    use crate::preset::{ModelSection, NpuSection, Preset};

    /// A preset that carries only what the document reads.
    fn preset(key: &str, ctx: Option<u64>) -> Preset {
        Preset {
            model:     ModelSection {
                key: key.to_string(),
                ctx,
                ..ModelSection::default()
            },
            npu:       NpuSection::default(),
            cache_dir: None
        }
    }

    #[test]
    fn the_preset_document_marks_the_active_one() {
        let presets = vec![
            ("fast".to_string(), preset("qwen4-35b", Some(32_768))),
            ("roomy".to_string(), preset("qwen38-flash-next", None)),
        ];
        let document = preset_list_document(Some("roomy"), &presets, None);
        assert_eq!(document["total"], json!(2));
        assert_eq!(document["items"][0]["active"], json!(false));
        assert_eq!(document["items"][1]["active"], json!(true));
        assert_eq!(document["items"][0]["context"], json!(32_768));
        assert_eq!(document["items"][1]["model"], json!("qwen38-flash-next"));
    }
}
