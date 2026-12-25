// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What a weights folder says about itself.
//!
//! The conversion manifest records the recipe and the policy the converter
//! ran with, the model configuration names the architecture and the native
//! context, the generation configuration names the sampling defaults, and the
//! chat template names the reasoning effort levels it accepts. The facts come
//! from those files and from no other place: a folder that carries none of
//! them answers with what it does carry, and a checkpoint name stays the last
//! resort for the recipe alone.

use std::{fs, path::Path};

use serde::Deserialize;

/// The facts a weights folder declares about itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    /// The quantisation recipe the converter ran with, `ht4` for example.
    pub recipe:       Option<String>,
    /// The whole conversion policy the manifest records.
    pub policy:       Option<String>,
    /// The architecture the weights hold, `qwen4_moe` for example.
    pub architecture: Option<String>,
    /// The parameters the trunk's tensor shapes add up to.
    pub parameters:   Option<u64>,
    /// The native context the model configuration names.
    pub context:      Option<u64>,
    /// The sampling defaults the generation configuration names.
    pub sampling:     Option<Sampling>,
    /// The reasoning effort levels the chat template accepts.
    pub efforts:      Vec<String>
}

impl Facts {
    /// Read the facts the folder at `dir` declares.
    ///
    /// # Arguments
    ///
    /// * `dir` — the folder that holds the weights.
    /// * `checkpoint` — the checkpoint file name the deployment runs, the stem
    ///   of which names the trunk in the manifest.
    #[must_use]
    pub fn read(dir: &Path, checkpoint: Option<&str>) -> Self {
        let mut facts = Self::default();
        if let Some(manifest) = read_file(&dir.join("conversion-manifest.json"))
            .and_then(|text| serde_json::from_str::<Manifest>(&text).ok())
        {
            facts.recipe = filled(manifest.options.as_ref().and_then(|o| o.profile.as_deref()));
            facts.policy = filled(manifest.policy.as_deref());
            facts.architecture = filled(
                manifest
                    .plan
                    .as_ref()
                    .and_then(|p| p.architecture.as_deref())
            );
            facts.parameters = trunk_parameters(manifest.plan.as_ref(), checkpoint);
        }
        facts.context = config_context(dir);
        facts.sampling = sampling_defaults(dir);
        facts.efforts = template_efforts(dir);
        facts
    }
}

/// The sampling defaults a weights folder asks for.
///
/// Every field stays optional: the folders on this machine disagree about which
/// of them they carry, and a setting a folder never names is one the folder
/// leaves to the engine.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Sampling {
    /// Whether the folder asks for sampling at all.
    #[serde(default)]
    pub do_sample:          Option<bool>,
    /// The temperature the folder asks for.
    #[serde(default)]
    pub temperature:        Option<f64>,
    /// The nucleus the folder asks for.
    #[serde(default)]
    pub top_p:              Option<f64>,
    /// The top-k the folder asks for.
    #[serde(default)]
    pub top_k:              Option<u64>,
    /// The repetition penalty the folder asks for.
    #[serde(default)]
    pub repetition_penalty: Option<f64>
}

impl Sampling {
    /// Whether the configuration names at least one of these settings.
    ///
    /// A generation configuration that names none of them carries no default
    /// worth reporting, so the facts stay empty rather than empty in fields.
    #[must_use]
    pub const fn known(&self) -> bool {
        self.do_sample.is_some()
            || self.temperature.is_some()
            || self.top_p.is_some()
            || self.top_k.is_some()
            || self.repetition_penalty.is_some()
    }
}

fn trunk_parameters(plan: Option<&Plan>, checkpoint: Option<&str>) -> Option<u64> {
    let stem = checkpoint
        .map(|name| name.rsplit('/').next().unwrap_or(name))
        .and_then(|name| name.split('.').next())
        .unwrap_or_default();
    plan?
        .files
        .iter()
        .find(|file| stem.is_empty() || file.identity == stem || file.filename == stem)
        .map(|file| {
            file.tensors
                .iter()
                .map(|tensor| {
                    tensor
                        .shape
                        .iter()
                        .try_fold(1u64, |total, axis| total.checked_mul(*axis))
                })
                .reduce(|left, right| left.zip(right).map(|(a, b)| a.saturating_add(b)))
                .and_then(|count| count)
                .unwrap_or(0)
        })
}

fn config_context(dir: &Path) -> Option<u64> {
    let text = read_file(&dir.join("config.json"))?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let top = value
        .get("max_position_embeddings")
        .and_then(serde_json::Value::as_u64);
    let inner = value
        .get("text_config")
        .and_then(|text| text.get("max_position_embeddings"))
        .and_then(serde_json::Value::as_u64);
    [top, inner].into_iter().flatten().max()
}

fn sampling_defaults(dir: &Path) -> Option<Sampling> {
    let paths = [
        dir.join("tokenizer/generation_config.json"),
        dir.join("generation_config.json")
    ];
    let text = paths.iter().find_map(|path| read_file(path))?;
    let parsed: Sampling = serde_json::from_str(&text).ok()?;
    parsed.known().then_some(parsed)
}

fn template_efforts(dir: &Path) -> Vec<String> {
    let paths = [
        dir.join("tokenizer/chat_template.jinja"),
        dir.join("chat_template.jinja"),
        dir.join("tokenizer/chat_template.j2")
    ];
    paths
        .iter()
        .find_map(|path| read_file(path).and_then(|text| efforts_in(&text)))
        .unwrap_or_default()
}

fn efforts_in(template: &str) -> Option<Vec<String>> {
    let start = template.find("reasoning_effort")?;
    let window = &template[start..];
    let open = window.find("not in (")? + "not in (".len();
    let close = window[open..].find(')')? + open;
    let quoted: Vec<String> = window[open..close]
        .split('\'')
        .skip(1)
        .step_by(2)
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect();
    if quoted.is_empty() {
        return None;
    }
    Some(quoted)
}

fn read_file(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn filled(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

#[derive(Debug, Deserialize)]
struct Manifest {
    #[serde(default)]
    policy:  Option<String>,
    #[serde(default)]
    options: Option<Options>,
    #[serde(default)]
    plan:    Option<Plan>
}

#[derive(Debug, Deserialize)]
struct Options {
    #[serde(default)]
    profile: Option<String>
}

#[derive(Debug, Deserialize)]
struct Plan {
    #[serde(default)]
    architecture: Option<String>,
    #[serde(default)]
    files:        Vec<File>
}

#[derive(Debug, Deserialize)]
struct File {
    #[serde(default)]
    identity: String,
    #[serde(default)]
    filename: String,
    #[serde(default)]
    tensors:  Vec<Tensor>
}

#[derive(Debug, Deserialize)]
struct Tensor {
    #[serde(default)]
    shape: Vec<u64>
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_efforts_come_from_the_templates_own_list() {
        let template = "{%- if reasoning_effort is not none and reasoning_effort not in ('xhigh', 'high', 'low', 'off') -%}";
        assert_eq!(
            efforts_in(template),
            Some(vec![
                "xhigh".to_string(),
                "high".to_string(),
                "low".to_string(),
                "off".to_string()
            ])
        );
    }

    #[test]
    fn a_template_without_the_list_names_no_effort() {
        assert_eq!(efforts_in("a template that never mentions it"), None);
    }

    #[test]
    fn the_sampling_defaults_come_from_the_generation_configuration() {
        let dir = std::env::temp_dir().join("xenon-facts-sampling");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("tokenizer")).expect("the folder");
        fs::write(
            dir.join("tokenizer/generation_config.json"),
            r#"{"do_sample": true, "temperature": 1.0, "top_k": 20, "top_p": 0.95,
                "eos_token_id": [248046, 248044]}"#
        )
        .expect("the generation configuration");

        let sampling = Facts::read(&dir, None).sampling.expect("the sampling");
        assert_eq!(sampling.do_sample, Some(true));
        assert_eq!(sampling.temperature, Some(1.0));
        assert_eq!(sampling.top_k, Some(20));
        assert_eq!(sampling.top_p, Some(0.95));
        assert_eq!(sampling.repetition_penalty, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_configuration_that_names_no_setting_reports_no_default() {
        let dir = std::env::temp_dir().join("xenon-facts-token-ids-only");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("tokenizer")).expect("the folder");
        fs::write(
            dir.join("tokenizer/generation_config.json"),
            r#"{"eos_token_id": 200006, "pad_token_id": 199999}"#
        )
        .expect("the generation configuration");

        assert_eq!(Facts::read(&dir, None).sampling, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_answers_with_what_it_carries() {
        let dir = std::env::temp_dir().join("xenon-facts-read");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("tokenizer")).expect("the folder");
        fs::write(
            dir.join("conversion-manifest.json"),
            r#"{"policy": "bf16-hgn-ht4", "options": {"profile": "ht4"},
                "plan": {"architecture": "qwen4_moe", "files": [
                  {"identity": "qwen4-35b-a3b-ht4", "filename": "model.hgn",
                   "tensors": [{"shape": [2048, 2048]}, {"shape": [4]}]},
                  {"identity": "qwen4-35b-a3b-vision", "filename": "vision.hgn",
                   "tensors": [{"shape": [8]}]}]}}"#
        )
        .expect("the manifest");
        fs::write(
            dir.join("config.json"),
            r#"{"text_config": {"max_position_embeddings": 1048576}}"#
        )
        .expect("the config");
        fs::write(
            dir.join("tokenizer/chat_template.jinja"),
            "reasoning_effort not in ('xhigh', 'high', 'off')"
        )
        .expect("the template");

        let facts = Facts::read(&dir, Some("qwen4-35b-a3b-ht4.hgn"));
        assert_eq!(facts.recipe.as_deref(), Some("ht4"));
        assert_eq!(facts.policy.as_deref(), Some("bf16-hgn-ht4"));
        assert_eq!(facts.architecture.as_deref(), Some("qwen4_moe"));
        assert_eq!(facts.parameters, Some(2048 * 2048 + 4));
        assert_eq!(facts.context, Some(1_048_576));
        assert_eq!(facts.efforts, vec!["xhigh", "high", "off"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
