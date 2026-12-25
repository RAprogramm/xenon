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

/// The document the `config get` command prints with `--json`.
///
/// A setting the file leaves out carries a null value, so a consumer tells an
/// unwritten setting from one written empty.
#[must_use]
pub fn config_get_document(key: &str, value: Option<&str>) -> Value {
    json!({
        "key": key,
        "value": value.map(|value| masked(key, value))
    })
}

/// The facts the `config context` report carries.
pub struct ContextReport {
    /// The `HALOGEN_CTX` the settings write, when they write one.
    pub setting: Option<u64>,
    /// The registry key of the model the next start runs, when one is selected.
    pub model:   Option<String>,
    /// The context length the model holds, when the model is known.
    pub native:  Option<u64>,
    /// The `HALOGEN_KV_POOL_POSITIONS` the settings write, when they write one.
    pub pool:    Option<u64>
}

impl ContextReport {
    /// The context the next start runs with: the setting, then the model.
    #[must_use]
    pub fn effective(&self) -> Option<u64> {
        self.setting.or(self.native)
    }
}

/// The document the `config context` command prints with `--json`.
#[must_use]
pub fn config_context_document(report: &ContextReport) -> Value {
    let covers = match (report.pool, report.effective()) {
        (Some(pool), Some(context)) => Some(pool >= context),
        _ => None
    };
    json!({
        "setting": report.setting,
        "model": report.model,
        "native": report.native,
        "pool": report.pool,
        "effective": report.effective(),
        "pool_covers_context": covers
    })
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

    use super::{
        ContextReport, config_context_document, config_get_document, preset_list_document
    };
    use crate::preset::{ModelSection, NpuSection, Preset};

    #[test]
    fn the_get_document_carries_a_null_for_an_unwritten_setting() {
        let written = config_get_document("PORT", Some("9999"));
        assert_eq!(written["value"], json!("9999"));
        let unwritten = config_get_document("HALOGEN_CTX", None);
        assert_eq!(unwritten["value"], serde_json::Value::Null);
        assert_eq!(unwritten["key"], json!("HALOGEN_CTX"));
    }

    #[test]
    fn the_get_document_masks_a_secret() {
        let document = config_get_document("HALOGEN_API_KEY", Some("secret-value"));
        assert_eq!(document["value"], json!("secr...alue"));
    }

    #[test]
    fn the_context_document_reports_the_pool_against_the_effective_context() {
        let report = ContextReport {
            setting: Some(1_048_576),
            model:   Some(String::from("qwen4-35b")),
            native:  Some(1_048_576),
            pool:    Some(262_144)
        };
        let document = config_context_document(&report);
        assert_eq!(document["effective"], json!(1_048_576));
        assert_eq!(document["pool_covers_context"], json!(false));
        let roomy = ContextReport {
            pool: Some(2_097_152),
            ..report
        };
        assert_eq!(
            config_context_document(&roomy)["pool_covers_context"],
            json!(true)
        );
    }

    #[test]
    fn the_context_document_says_nothing_about_a_pool_it_cannot_read() {
        let report = ContextReport {
            setting: None,
            model:   None,
            native:  None,
            pool:    None
        };
        let document = config_context_document(&report);
        assert_eq!(document["effective"], serde_json::Value::Null);
        assert_eq!(document["pool_covers_context"], serde_json::Value::Null);
    }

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
