// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The Loom program package a checkpoint names.

use std::{
    collections::BTreeSet,
    fs::read_to_string,
    path::{Path, PathBuf}
};

use crate::{
    config::Config,
    error::{AppError, AppResult}
};

/// The file every Loom program package holds.
const PACKAGE_MANIFEST: &str = "model.json";

/// The file beside the manifest that carries the package's chat block.
const CHAT_BLOCK: &str = "llm_config.json";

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

/// The kind of program a Loom package serves, as its manifest names it.
///
/// The kind decides which routes the server answers: a text package
/// answers the chat routes, a speech package the speech route, a
/// recognition package the transcription route, an image package the
/// image routes, and a mesh package the 3D route. The text routes answer
/// a package of another kind with a 400 that names the route it serves.
/// Halogen Flash does not serve embedding packages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PackageKind {
    /// A text program: chat, tool calls, and structured output.
    Text,
    /// A speech program: text in, audio out.
    Speech,
    /// A recognition program: audio in, text out.
    Recognition,
    /// An image program: a prompt in, a picture out.
    Image,
    /// A mesh program: a prompt and a picture in, a 3D model out.
    Mesh,
    /// An embedding program: texts as vectors. Halogen Flash does not
    /// serve these.
    Embedding
}

impl PackageKind {
    /// The kind as the manifest and the routes name it.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Speech => "speech",
            Self::Recognition => "recognition",
            Self::Image => "image",
            Self::Mesh => "mesh",
            Self::Embedding => "embedding"
        }
    }

    /// The kind a manifest string names, trimmed and case-folded the way
    /// the start script reads it. A string no kind matches is no kind.
    fn parse(value: &str) -> Option<Self> {
        let value = value.trim().to_ascii_lowercase();
        match value.as_str() {
            "text" => Some(Self::Text),
            "speech" => Some(Self::Speech),
            "recognition" => Some(Self::Recognition),
            "image" => Some(Self::Image),
            "mesh" => Some(Self::Mesh),
            "embedding" => Some(Self::Embedding),
            _ => None
        }
    }
}

/// The kind of program the package serves, as its manifest names it.
///
/// The manifest holds `services`, each carrying a `kind`, and `presets`
/// that pick a service. The kind the server runs is the kind of the
/// service the default preset names; with no preset, a package whose
/// services all carry one kind serves that kind, and a package that mixes
/// kinds serves `text` when one of them is text. The answer is `None`
/// when the manifest is missing, unreadable, or names no kind.
#[must_use]
pub fn loom_package_kind(package: &Path) -> Option<PackageKind> {
    let text = read_to_string(package.join(PACKAGE_MANIFEST)).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).ok()?;
    let services = manifest.get("services")?.as_object()?;
    let kind_of = |name: &str| {
        services
            .get(name)
            .and_then(|service| service.get("kind"))
            .and_then(serde_json::Value::as_str)
            .and_then(PackageKind::parse)
    };
    if let Some(service) = manifest
        .pointer("/presets/default/service")
        .and_then(serde_json::Value::as_str)
        && let Some(kind) = kind_of(service)
    {
        return Some(kind);
    }
    let kinds: BTreeSet<PackageKind> = services
        .values()
        .filter_map(|service| service.get("kind")?.as_str())
        .filter_map(PackageKind::parse)
        .collect();
    match kinds.len() {
        1 => kinds.into_iter().next(),
        _ if kinds.contains(&PackageKind::Text) => Some(PackageKind::Text),
        _ => None
    }
}

/// The `HALOGEN_MODEL_ID` override when it carries a usable id.
///
/// The override answers for the package's own `model.id`: the server
/// answers as this id instead of the manifest's. A value that is missing,
/// blank, or whitespace only is no override at all, so it answers `None`
/// and the manifest id stands.
#[must_use]
pub fn configured_model_id(config: &Config) -> Option<&str> {
    config
        .halogen_model_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

/// The name the package serves under: the configured id first, then the id
/// the manifest names, then the folder's name.
#[must_use]
pub fn loom_package_name(config: &Config, package: &Path) -> String {
    if let Some(id) = configured_model_id(config) {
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
/// before the container runs, with the command that answers it.
///
/// # Errors
///
/// Returns the refusal when the package names no id and the
/// configuration names none either.
pub fn refuse_package_without_id(config: &Config, package: &Path) -> AppResult<()> {
    if loom_package_id(package).is_some() || configured_model_id(config).is_some() {
        return Ok(());
    }
    Err(AppError::Generic {
        message: format!(
            "The Loom package {} names no model id, so Halogen Flash refuses to start. \
             Run `xenon config set HALOGEN_MODEL_ID <name>` to set the name the \
             server answers as.",
            package.display()
        )
    })
}

/// Refuse a package Halogen Flash does not serve.
///
/// Embedding packages are not served: the server refuses them, so the
/// refusal prints here, before the container runs, with the setting that
/// answers it. A package whose manifest names no kind is not refused
/// here: the server is the one that reads it at start.
///
/// # Errors
///
/// Returns the refusal when the package serves the embedding kind.
pub fn refuse_embedding_package(package: &Path) -> AppResult<()> {
    if loom_package_kind(package) == Some(PackageKind::Embedding) {
        return Err(AppError::Generic {
            message: format!(
                "The Loom package {} is an embedding package, and Halogen Flash does not \
                 serve it. Name a text, speech, recognition, image, or mesh package \
                 instead: `xenon config set HALOGEN_CHECKPOINT <path>`.",
                package.display()
            )
        });
    }
    Ok(())
}

/// A request field the Halogen Flash server refuses on a Loom package.
///
/// A field the package would drop silently is refused with a 400 that names
/// the field. Every variant comes from the artifacts the package holds —
/// the chat block of `llm_config.json`, the sampling options the manifest
/// declares, and the sampler knob the configuration names — never from a
/// guess about the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefusedField {
    /// `tools`: the package's chat format has no tool calls.
    Tools,
    /// `reasoning: none`: the package always thinks.
    ReasoningNone,
    /// The penalties and `logit_bias`: the package cannot take the sampler
    /// overlay, because `HALOGEN_LOOM_SAMPLER` is off.
    Penalties,
    /// `min_p`: the package neither takes the overlay nor declares `min_p`
    /// itself among its sampling options.
    MinP,
    /// `logprobs` and `top_logprobs`: the program runs without its logits
    /// export, which slows every request while it is on.
    Logprobs
}

impl RefusedField {
    /// The field as the report names it.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::ReasoningNone => "reasoning none",
            Self::Penalties => "penalties, logit_bias",
            Self::MinP => "min_p",
            Self::Logprobs => "logprobs, top_logprobs"
        }
    }
}

/// The sampling options the package's presets declare, as the server reads
/// them: the named preset's when the configuration names one the manifest
/// holds, every preset's otherwise.
fn declared_sampling_options(package: &Path, config: &Config) -> BTreeSet<String> {
    let manifest: serde_json::Value = read_to_string(package.join(PACKAGE_MANIFEST))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(serde_json::Value::Null);
    let presets = manifest
        .get("presets")
        .and_then(serde_json::Value::as_object);
    let named = config
        .halogen_loom_preset
        .as_deref()
        .filter(|preset| !preset.is_empty())
        .and_then(|preset| presets.and_then(|presets| presets.get(preset)));
    let pool: Vec<&serde_json::Value> = named.into_iter().collect();
    let pool = if pool.is_empty() {
        presets.map_or_else(Vec::new, |presets| presets.values().collect())
    } else {
        pool
    };
    let mut keys = BTreeSet::new();
    for preset in pool {
        if let Some(sampling) = preset
            .get("options")
            .and_then(|options| options.get("sampling"))
            .and_then(serde_json::Value::as_object)
        {
            keys.extend(sampling.keys().cloned());
        }
    }
    keys
}

/// The request fields the server refuses on the package, in the order the
/// refusals fire, derived from the artifacts the package holds.
///
/// The chat block of `llm_config.json` decides the tool and thinking
/// refusals the way the server reads it: a package that carries the block
/// defaults `call_format` to `none` and `thinking` to `never`, a package
/// that carries none defaults to `native` and `toggle`. The sampler
/// refusal fires only when `HALOGEN_LOOM_SAMPLER` is off — whether the
/// package holds the overlay itself is the server's decision at load, and
/// the artifacts do not state it. `min_p` refuses with the overlay off
/// unless the package declares it among its sampling options. `logprobs`
/// and `top_logprobs` refuse always: no setting arms the program's logits
/// export.
#[must_use]
pub fn package_refusals(package: &Path, config: &Config) -> Vec<RefusedField> {
    let chat_block: serde_json::Value = read_to_string(package.join(CHAT_BLOCK))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or(serde_json::Value::Null);
    let (call_format, thinking) = if chat_block.is_null() {
        ("native", "toggle")
    } else {
        let chat = chat_block.get("chat");
        let call_format = chat
            .and_then(|chat| chat.get("call_format"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("none");
        let thinking = chat
            .and_then(|chat| chat.get("thinking"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("never");
        (call_format, thinking)
    };
    let mut refused = Vec::new();
    if call_format == "none" {
        refused.push(RefusedField::Tools);
    }
    if thinking == "always" {
        refused.push(RefusedField::ReasoningNone);
    }
    if config.halogen_loom_sampler == Some(false) {
        refused.push(RefusedField::Penalties);
        if !declared_sampling_options(package, config).contains("min_p") {
            refused.push(RefusedField::MinP);
        }
    }
    refused.push(RefusedField::Logprobs);
    refused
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
        assert!(message.contains("xenon config set"), "{message}");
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
    fn a_blank_override_answers_nothing() {
        let dir = package_with("{}");
        for value in ["", "   "] {
            let config = Config {
                halogen_model_id: Some(value.to_string()),
                ..Config::default()
            };
            assert_eq!(configured_model_id(&config), None);
            let error = refuse_package_without_id(&config, dir.path())
                .expect_err("a blank override is not an answer");
            assert!(error.to_string().contains("HALOGEN_MODEL_ID"));
        }
    }

    #[test]
    fn the_override_trims_to_the_id_it_names() {
        let config = Config {
            halogen_model_id: Some("  named  ".to_string()),
            ..Config::default()
        };
        assert_eq!(configured_model_id(&config), Some("named"));
        let dir = package_with("{}");
        assert_eq!(loom_package_name(&config, dir.path()), "named");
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

    /// A package folder whose single service carries the kind given.
    fn package_of_kind(kind: &str) -> tempfile::TempDir {
        package_with(&format!(
            r#"{{"model": {{"id": "pkg"}}, "services": {{"main": {{"kind": "{kind}"}}}}}}"#
        ))
    }

    #[test]
    fn every_kind_parses_from_its_manifest() {
        for (kind, expected) in [
            ("text", PackageKind::Text),
            ("speech", PackageKind::Speech),
            ("recognition", PackageKind::Recognition),
            ("image", PackageKind::Image),
            ("mesh", PackageKind::Mesh),
            ("embedding", PackageKind::Embedding)
        ] {
            let dir = package_of_kind(kind);
            assert_eq!(
                loom_package_kind(dir.path()),
                Some(expected),
                "the {kind} package"
            );
        }
    }

    #[test]
    fn the_kind_trims_and_folds_case() {
        let dir = package_of_kind("  Speech  ");
        assert_eq!(loom_package_kind(dir.path()), Some(PackageKind::Speech));
        let folded = package_of_kind("RECOGNITION");
        assert_eq!(
            loom_package_kind(folded.path()),
            Some(PackageKind::Recognition)
        );
    }

    #[test]
    fn the_default_preset_names_the_service_the_package_serves() {
        let dir = package_with(
            r#"{
                "services": {
                    "writer": {"kind": "text"},
                    "reader": {"kind": "recognition"}
                },
                "presets": {"default": {"service": "reader"}}
            }"#
        );
        assert_eq!(
            loom_package_kind(dir.path()),
            Some(PackageKind::Recognition)
        );
    }

    #[test]
    fn a_preset_service_without_a_kind_falls_back_to_the_services() {
        let dir = package_with(
            r#"{
                "services": {"main": {"kind": "image"}},
                "presets": {"default": {"service": "other"}}
            }"#
        );
        assert_eq!(loom_package_kind(dir.path()), Some(PackageKind::Image));
    }

    #[test]
    fn mixed_kinds_serve_text_when_one_service_is_text() {
        let dir = package_with(
            r#"{"services": {"talk": {"kind": "speech"}, "write": {"kind": "text"}}}"#
        );
        assert_eq!(loom_package_kind(dir.path()), Some(PackageKind::Text));
    }

    #[test]
    fn mixed_kinds_without_text_name_no_kind() {
        let dir = package_with(
            r#"{"services": {"talk": {"kind": "speech"}, "draw": {"kind": "image"}}}"#
        );
        assert_eq!(loom_package_kind(dir.path()), None);
    }

    #[test]
    fn a_manifest_without_services_names_no_kind() {
        let empty = package_with("{}");
        assert_eq!(loom_package_kind(empty.path()), None);
        let no_services = package_with(r#"{"model": {"id": "x"}, "presets": {}}"#);
        assert_eq!(loom_package_kind(no_services.path()), None);
        let broken = package_with("not json");
        assert_eq!(loom_package_kind(broken.path()), None);
        let missing = package_with("");
        assert_eq!(loom_package_kind(missing.path()), None);
    }

    #[test]
    fn an_unknown_kind_string_is_no_kind() {
        let dir = package_of_kind("audio");
        assert_eq!(loom_package_kind(dir.path()), None);
    }

    #[test]
    fn the_kind_names_itself_as_the_manifest_and_the_routes_do() {
        assert_eq!(PackageKind::Text.as_str(), "text");
        assert_eq!(PackageKind::Speech.as_str(), "speech");
        assert_eq!(PackageKind::Recognition.as_str(), "recognition");
        assert_eq!(PackageKind::Image.as_str(), "image");
        assert_eq!(PackageKind::Mesh.as_str(), "mesh");
        assert_eq!(PackageKind::Embedding.as_str(), "embedding");
    }

    #[test]
    fn an_embedding_package_is_refused_with_the_kinds_it_does_serve() {
        let dir = package_of_kind("embedding");
        let error =
            refuse_embedding_package(dir.path()).expect_err("an embedding package is not served");
        let message = error.to_string();
        assert!(message.contains("embedding package"), "{message}");
        assert!(message.contains("does not serve"), "{message}");
        assert!(
            message.contains("HALOGEN_CHECKPOINT"),
            "{message} names the setting that answers"
        );
        assert!(
            message.contains(&dir.path().display().to_string()),
            "{message}"
        );
    }

    #[test]
    fn a_served_kind_package_is_not_refused() {
        for kind in ["text", "speech", "recognition", "image", "mesh"] {
            let dir = package_of_kind(kind);
            refuse_embedding_package(dir.path()).expect("the kind is served");
        }
    }

    #[test]
    fn a_package_whose_manifest_names_no_kind_is_not_refused_here() {
        let dir = package_with("{}");
        refuse_embedding_package(dir.path()).expect("the server reads the manifest at start");
    }

    /// A configuration that names the preset and the sampler knob given.
    fn config_serving(preset: Option<&str>, sampler: Option<bool>) -> Config {
        Config {
            halogen_loom_preset: preset.map(str::to_string),
            halogen_loom_sampler: sampler,
            ..Config::default()
        }
    }

    /// A package folder holding the manifest and the chat block given.
    fn package_with_chat(manifest: &str, chat: &str) -> tempfile::TempDir {
        let dir = package_with(manifest);
        write(dir.path().join(CHAT_BLOCK), chat).expect("the chat block");
        dir
    }

    #[test]
    fn a_package_without_a_chat_block_keeps_tools_and_thinking() {
        let dir = package_with("{}");
        let refused = package_refusals(dir.path(), &config_serving(None, None));
        assert_eq!(
            refused,
            vec![RefusedField::Logprobs],
            "the format defaults to native, thinking to toggle, and the logits export never arms"
        );
    }

    #[test]
    fn a_chat_block_without_a_call_format_refuses_tools() {
        let dir = package_with_chat("{}", r#"{"chat": {"thinking": "never"}}"#);
        let refused = package_refusals(dir.path(), &config_serving(None, None));
        assert!(
            refused.contains(&RefusedField::Tools),
            "the generated package defaults to no tool calls"
        );
        assert!(!refused.contains(&RefusedField::ReasoningNone));
    }

    #[test]
    fn a_chat_format_with_tool_calls_keeps_tools() {
        let dir = package_with_chat(
            "{}",
            r#"{"chat": {"call_format": "harmony", "thinking": "toggle"}}"#
        );
        let refused = package_refusals(dir.path(), &config_serving(None, None));
        assert!(!refused.contains(&RefusedField::Tools));
        assert!(!refused.contains(&RefusedField::ReasoningNone));
    }

    #[test]
    fn an_always_thinking_package_refuses_reasoning_none() {
        let dir = package_with_chat(
            "{}",
            r#"{"chat": {"call_format": "none", "thinking": "always"}}"#
        );
        let refused = package_refusals(dir.path(), &config_serving(None, None));
        assert_eq!(
            refused,
            vec![
                RefusedField::Tools,
                RefusedField::ReasoningNone,
                RefusedField::Logprobs
            ]
        );
    }

    #[test]
    fn a_broken_chat_block_counts_as_no_chat_block() {
        let dir = package_with_chat("{}", "not json");
        let refused = package_refusals(dir.path(), &config_serving(None, None));
        assert!(!refused.contains(&RefusedField::Tools));
        let list = package_with_chat("{}", "[]");
        assert!(
            !package_refusals(list.path(), &config_serving(None, None))
                .contains(&RefusedField::Tools)
        );
    }

    #[test]
    fn the_sampler_knob_off_refuses_the_penalties_and_logit_bias() {
        let dir = package_with("{}");
        let refused = package_refusals(dir.path(), &config_serving(None, Some(false)));
        assert!(refused.contains(&RefusedField::Penalties));
        assert!(
            refused.contains(&RefusedField::MinP),
            "the package declares no min_p"
        );
        let on = package_refusals(dir.path(), &config_serving(None, Some(true)));
        assert!(
            !on.contains(&RefusedField::Penalties) && !on.contains(&RefusedField::MinP),
            "the overlay decision is the server's at load"
        );
        let unset = package_refusals(dir.path(), &config_serving(None, None));
        assert!(!unset.contains(&RefusedField::Penalties));
        assert!(!unset.contains(&RefusedField::MinP));
    }

    #[test]
    fn a_declared_min_p_takes_the_packages_own_path() {
        let dir =
            package_with(r#"{"presets": {"default": {"options": {"sampling": {"min_p": {}}}}}}"#);
        let refused = package_refusals(dir.path(), &config_serving(None, Some(false)));
        assert!(refused.contains(&RefusedField::Penalties));
        assert!(
            !refused.contains(&RefusedField::MinP),
            "min_p is declared among the sampling options"
        );
    }

    #[test]
    fn the_named_preset_decides_the_declared_options() {
        let dir = package_with(
            r#"{"presets": {"default": {"options": {"sampling": {"min_p": {}}}}, "fast": {"options": {"sampling": {}}}}}"#
        );
        let refused = package_refusals(dir.path(), &config_serving(Some("fast"), Some(false)));
        assert!(
            refused.contains(&RefusedField::MinP),
            "the named preset declares no min_p"
        );
        let unnamed = package_refusals(dir.path(), &config_serving(None, Some(false)));
        assert!(
            !unnamed.contains(&RefusedField::MinP),
            "with no preset named every preset's options union"
        );
    }

    #[test]
    fn an_unknown_preset_falls_back_to_every_preset() {
        let dir =
            package_with(r#"{"presets": {"default": {"options": {"sampling": {"min_p": {}}}}}}"#);
        let refused = package_refusals(dir.path(), &config_serving(Some("missing"), Some(false)));
        assert!(
            !refused.contains(&RefusedField::MinP),
            "every preset declares min_p"
        );
    }

    #[test]
    fn each_field_names_itself_as_the_report_names_it() {
        assert_eq!(RefusedField::Tools.as_str(), "tools");
        assert_eq!(RefusedField::ReasoningNone.as_str(), "reasoning none");
        assert_eq!(RefusedField::Penalties.as_str(), "penalties, logit_bias");
        assert_eq!(RefusedField::MinP.as_str(), "min_p");
        assert_eq!(RefusedField::Logprobs.as_str(), "logprobs, top_logprobs");
    }
}
