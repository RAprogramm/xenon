// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Model registry definitions — the single source of truth for all models.
//! Matches halogen-flash-server's supported models exactly per docs.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::{
    error::{AppError, AppResult},
    registry::upstream::{current, current_model}
};

/// Known model keys — matches server's `HALOGEN_CHECKPOINT` detection.
/// See: <https://github.com/peonist-ai/halogen-flash-server/blob/main/docs/FLAGS.md>
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, clap::ValueEnum)]
pub enum ModelKey {
    /// Qwen3.8-Flash-Next (main model) — v2 checkpoint default since 0.15.0
    #[value(name = "qwen3.8")]
    Qwen,
    /// Inkling-2-Mini preview — 1M context, image input
    #[value(name = "inkling")]
    Inkling,
    /// Flint preview — 40B `MoE`, ~2.5B active
    #[value(name = "flint")]
    Flint,
    /// Qwen3.8-27B — separate checkpoint, runs in same image since 0.21.0
    #[value(name = "qwen27b")]
    Qwen27B,
    /// Qwen4-35B-A3B — separate checkpoint, image input since 0.22.2
    #[value(name = "qwen4-35b")]
    Qwen4_35B
}

impl ModelKey {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Qwen => "qwen3.8",
            Self::Inkling => "inkling",
            Self::Flint => "flint",
            Self::Qwen27B => "qwen27b",
            Self::Qwen4_35B => "qwen4-35b"
        }
    }

    #[must_use]
    pub const fn label(&self) -> ModelLabel {
        match self {
            Self::Qwen => ModelLabel::Qwen38FlashNext,
            Self::Inkling => ModelLabel::Inkling,
            Self::Flint => ModelLabel::Flint,
            Self::Qwen27B => ModelLabel::Qwen38_27B,
            Self::Qwen4_35B => ModelLabel::Qwen4_35B
        }
    }

    /// The name the display surfaces show for the model.
    ///
    /// The upstream catalog states the model in human words, and its label
    /// is the first answer; a model the catalog carries no entry for keeps
    /// its built-in label. The answer reads the catalog the machine holds —
    /// the stored cache or the snapshot built into the binary — so it works
    /// offline.
    #[must_use]
    pub fn display_label(&self) -> String {
        let catalog = current_model(self.upstream_key());
        display_label_from(*self, catalog.as_ref().map(|model| model.label.as_str()))
    }

    /// The key the upstream catalog lists this model under.
    ///
    /// The catalog keeps the main model under a shorter key than the one the
    /// command line takes.
    #[must_use]
    pub const fn upstream_key(&self) -> &'static str {
        match self {
            Self::Qwen => "qwen",
            _ => Self::as_str(self)
        }
    }

    /// The Hugging Face repository the model weights live in.
    ///
    /// The upstream catalog names the repository of every model; a model the
    /// catalog carries no entry for has no repository to answer with.
    #[must_use]
    pub fn source_repo(&self) -> Option<String> {
        current()
            .model(self.upstream_key())
            .map(|entry| entry.hf_repo.clone())
    }

    #[must_use]
    pub const fn container_name(&self) -> &'static str {
        match self {
            Self::Qwen | Self::Qwen27B | Self::Qwen4_35B => "halogen-flash",
            Self::Inkling => "halogen-inkling",
            Self::Flint => "halogen-flash-flint"
        }
    }

    #[must_use]
    pub const fn default_image(&self) -> Option<&'static str> {
        match self {
            Self::Qwen | Self::Qwen27B | Self::Qwen4_35B => None,
            Self::Inkling => {
                Some("ghcr.io/peonist-ai/halogen-flash-server:0.20.7-inkling-preview")
            }
            Self::Flint => Some("ghcr.io/peonist-ai/halogen-flash-server:0.21.0-flint-preview")
        }
    }

    /// The context length the model holds without a rescaling setting.
    ///
    /// The weights folder is the first answer and the upstream catalog the
    /// second; this one stands in when neither names a context. It is the
    /// native length, not the length the server picks when nothing is set:
    /// qwen4-35b holds a million positions and needs no rescaling to reach
    /// them, while the Flash-Next models hold 262,144 and reach further only
    /// with a rescaling factor.
    #[must_use]
    pub const fn default_context(&self) -> Option<u64> {
        match self {
            Self::Inkling | Self::Qwen4_35B => Some(1_048_576),
            Self::Qwen | Self::Flint | Self::Qwen27B => Some(262_144)
        }
    }

    #[must_use]
    pub const fn serve_model(&self) -> Option<&'static str> {
        match self {
            Self::Flint => Some("flint"),
            Self::Qwen | Self::Inkling | Self::Qwen27B | Self::Qwen4_35B => None
        }
    }

    #[must_use]
    pub const fn mount_readonly(&self) -> bool {
        match self {
            Self::Flint => false,
            Self::Qwen | Self::Inkling | Self::Qwen27B | Self::Qwen4_35B => true
        }
    }

    #[must_use]
    pub const fn create_dir(&self) -> bool {
        match self {
            Self::Flint => true,
            Self::Qwen | Self::Inkling | Self::Qwen27B | Self::Qwen4_35B => false
        }
    }

    #[must_use]
    pub const fn env_image_override(&self) -> &'static str {
        match self {
            Self::Qwen | Self::Qwen27B | Self::Qwen4_35B => "HALOGEN_IMAGE",
            Self::Inkling => "HALOGEN_INKLING_IMAGE",
            Self::Flint => "HALOGEN_FLINT_IMAGE"
        }
    }

    /// Default checkpoint file for this model per server docs.
    ///
    /// The Inkling model stores the converted weights, and the Flint model
    /// stores a directory.
    #[must_use]
    pub const fn default_checkpoint(&self) -> &'static str {
        match self {
            Self::Qwen => "qwen38-flash-next-v2.hgn",
            Self::Inkling => "inkling-2-mini.hgn",
            Self::Flint => "flint-int4",
            Self::Qwen27B => "qwen38-27b-ht4.hgn",
            Self::Qwen4_35B => "qwen4-35b-a3b-ht4.hgn"
        }
    }

    /// The model a name the server serves belongs to.
    ///
    /// The server names what it answers for — `halogen-qwen3.8-flash-next` —
    /// and that name is the catalog repository without its owner. Every reader
    /// of "which model runs" goes through this match, so the answer comes from
    /// the machine rather than from a note the last command left behind.
    #[must_use]
    pub fn from_served_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        let served = lower.rsplit('/').next().unwrap_or(lower.as_str());
        if served.contains("flash-next") {
            return Some(Self::Qwen);
        }
        if served.contains("27b") {
            return Some(Self::Qwen27B);
        }
        if served.contains("35b") {
            return Some(Self::Qwen4_35B);
        }
        if served.contains("inkling") {
            return Some(Self::Inkling);
        }
        if served.contains("flint") {
            return Some(Self::Flint);
        }
        None
    }
}

/// The name the display surfaces show for the model, read from the label the
/// upstream catalog carries.
///
/// # Arguments
///
/// * `key` — the model the name is for.
/// * `catalog_label` — the label the catalog carries for the model, when it
///   carries one.
#[must_use]
pub fn display_label_from(key: ModelKey, catalog_label: Option<&str>) -> String {
    catalog_label.map_or_else(|| key.label().to_string(), str::to_owned)
}

impl fmt::Display for ModelKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for ModelKey {
    type Err = AppError;

    fn from_str(s: &str) -> AppResult<Self> {
        match s.to_lowercase().as_str() {
            "qwen3.8" => Ok(Self::Qwen),
            "inkling" => Ok(Self::Inkling),
            "flint" => Ok(Self::Flint),
            "qwen27b" | "qwen-27b" | "27b" => Ok(Self::Qwen27B),
            "qwen4-35b" | "qwen4" | "35b" => Ok(Self::Qwen4_35B),
            _ => Err(AppError::ModelNotFound {
                key: s.to_string()
            })
        }
    }
}

/// Human-readable model labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelLabel {
    Qwen38FlashNext,
    Inkling,
    Flint,
    Qwen38_27B,
    Qwen4_35B
}

impl fmt::Display for ModelLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Qwen38FlashNext => write!(f, "Qwen3.8-Flash-Next"),
            Self::Inkling => write!(f, "Inkling"),
            Self::Flint => write!(f, "Flint"),
            Self::Qwen38_27B => write!(f, "Qwen3.8-27B"),
            Self::Qwen4_35B => write!(f, "Qwen4-35B-A3B")
        }
    }
}

/// The container the main model runs in.
///
/// The main model shares one container name across the checkpoints that use
/// it, so the name is read from the model key rather than written out.
pub const MAIN_CONTAINER: &str = ModelKey::Qwen.container_name();

/// All known model keys in order (main models first).
pub const MODEL_KEYS: &[ModelKey] = &[
    ModelKey::Qwen,
    ModelKey::Inkling,
    ModelKey::Flint,
    ModelKey::Qwen27B,
    ModelKey::Qwen4_35B
];

/// Model registry entry with all metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRegistry {
    pub key:            ModelKey,
    pub label:          ModelLabel,
    pub container:      String,
    pub image:          Option<String>,
    pub context:        Option<u64>,
    pub serve_model:    Option<String>,
    pub mount_readonly: bool,
    pub create_dir:     bool
}

/// The context the model runs with.
///
/// The built-in table is the first answer and the catalog the second. A card
/// states the configuration it measured before it states its limit, so a
/// number scraped from one is a claim about a single run rather than about the
/// model; the table is read from the author's own words and wins. The catalog
/// answers for a model the table does not know.
///
/// # Arguments
///
/// * `key` — the model the context is for.
/// * `upstream` — the context the upstream catalog names, when it names one.
#[must_use]
pub fn context_for(key: ModelKey, upstream: Option<u64>) -> Option<u64> {
    key.default_context().or(upstream)
}

impl ModelRegistry {
    pub fn from_key(key: ModelKey) -> Self {
        Self {
            container: key.container_name().to_string(),
            image: key.default_image().map(String::from),
            context: context_for(
                key,
                current_model(key.upstream_key()).and_then(|model| model.context)
            ),
            serve_model: key.serve_model().map(String::from),
            mount_readonly: key.mount_readonly(),
            create_dir: key.create_dir(),
            label: key.label(),
            key
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::upstream::embedded;

    #[test]
    fn the_table_answers_before_a_number_scraped_from_a_card() {
        assert_eq!(context_for(ModelKey::Qwen, Some(524_288)), Some(262_144));
        assert_eq!(context_for(ModelKey::Qwen, None), Some(262_144));
        assert_eq!(context_for(ModelKey::Inkling, None), Some(1_048_576));
    }

    #[test]
    fn qwen4_holds_a_million_positions_without_a_rescaling_setting() {
        assert_eq!(context_for(ModelKey::Qwen4_35B, None), Some(1_048_576));
        assert_eq!(context_for(ModelKey::Qwen27B, None), Some(262_144));
    }

    #[test]
    fn test_model_key_from_str() {
        assert_eq!("qwen3.8".parse::<ModelKey>().unwrap(), ModelKey::Qwen);
        assert_eq!("inkling".parse::<ModelKey>().unwrap(), ModelKey::Inkling);
        assert_eq!("flint".parse::<ModelKey>().unwrap(), ModelKey::Flint);
        assert_eq!("qwen27b".parse::<ModelKey>().unwrap(), ModelKey::Qwen27B);
        assert_eq!(
            "qwen4-35b".parse::<ModelKey>().unwrap(),
            ModelKey::Qwen4_35B
        );
        assert!("invalid".parse::<ModelKey>().is_err());
    }

    #[test]
    fn test_model_key_display() {
        assert_eq!(ModelKey::Qwen.to_string(), "qwen3.8");
        assert_eq!(ModelKey::Inkling.to_string(), "inkling");
        assert_eq!(ModelKey::Flint.to_string(), "flint");
        assert_eq!(ModelKey::Qwen27B.to_string(), "qwen27b");
        assert_eq!(ModelKey::Qwen4_35B.to_string(), "qwen4-35b");
    }

    #[test]
    fn test_model_label_display() {
        assert_eq!(
            ModelLabel::Qwen38FlashNext.to_string(),
            "Qwen3.8-Flash-Next"
        );
        assert_eq!(ModelLabel::Inkling.to_string(), "Inkling");
        assert_eq!(ModelLabel::Flint.to_string(), "Flint");
        assert_eq!(ModelLabel::Qwen38_27B.to_string(), "Qwen3.8-27B");
        assert_eq!(ModelLabel::Qwen4_35B.to_string(), "Qwen4-35B-A3B");
    }

    #[test]
    fn the_display_label_reads_the_catalog_the_machine_holds() {
        assert_eq!(ModelKey::Qwen.display_label(), "Qwen3.8-Flash-Next");
        assert_eq!(ModelKey::Inkling.display_label(), "Inkling-2-Mini");
        assert_eq!(ModelKey::Qwen4_35B.display_label(), "Qwen4-35B-A3B");
    }

    #[test]
    fn the_catalog_label_wins_and_the_built_in_label_falls_back() {
        let registry = embedded().expect("the embedded snapshot parses");
        for key in MODEL_KEYS {
            let entry = registry
                .model(key.upstream_key())
                .expect("every model has a catalog entry");
            assert_eq!(
                display_label_from(*key, Some(entry.label.as_str())),
                entry.label
            );
            assert_eq!(display_label_from(*key, None), key.label().to_string());
        }
    }

    #[test]
    fn the_registry_entry_answers_the_name_every_display_surface_shows() {
        let catalog = embedded().expect("the embedded snapshot parses");
        for key in MODEL_KEYS {
            let registry = ModelRegistry::from_key(*key);
            let entry = catalog
                .model(key.upstream_key())
                .expect("every model has a catalog entry");
            assert_eq!(registry.key.display_label(), entry.label, "{key}");
        }
        let inkling = ModelRegistry::from_key(ModelKey::Inkling);
        assert_eq!(inkling.key.display_label(), "Inkling-2-Mini");
        assert_ne!(inkling.label.to_string(), inkling.key.display_label());
    }

    #[test]
    fn test_default_checkpoints() {
        assert_eq!(
            ModelKey::Qwen.default_checkpoint(),
            "qwen38-flash-next-v2.hgn"
        );
        assert_eq!(ModelKey::Qwen27B.default_checkpoint(), "qwen38-27b-ht4.hgn");
        assert_eq!(
            ModelKey::Qwen4_35B.default_checkpoint(),
            "qwen4-35b-a3b-ht4.hgn"
        );
    }

    #[test]
    fn a_served_name_names_one_model() {
        assert_eq!(
            ModelKey::from_served_name("halogen-qwen3.8-flash-next"),
            Some(ModelKey::Qwen)
        );
        assert_eq!(
            ModelKey::from_served_name("peonist-ai/halogen-qwen4-35b-a3b-ht4"),
            Some(ModelKey::Qwen4_35B)
        );
        assert_eq!(
            ModelKey::from_served_name("halogen-qwen3.8-27b-ht4"),
            Some(ModelKey::Qwen27B)
        );
        assert_eq!(ModelKey::from_served_name("qwen3-asr-0.6b"), None);
        assert_eq!(ModelKey::from_served_name(""), None);
    }

    #[test]
    fn test_upstream_keys() {
        assert_eq!(ModelKey::Qwen.upstream_key(), "qwen");
        assert_eq!(ModelKey::Qwen.as_str(), "qwen3.8");
        assert_eq!(ModelKey::Inkling.upstream_key(), "inkling");
        assert_eq!(ModelKey::Flint.upstream_key(), "flint");
        assert_eq!(ModelKey::Qwen27B.upstream_key(), "qwen27b");
        assert_eq!(ModelKey::Qwen4_35B.upstream_key(), "qwen4-35b");
    }

    #[test]
    fn every_model_has_a_catalog_entry() {
        let registry = embedded().expect("the embedded snapshot parses");
        for key in MODEL_KEYS {
            assert!(
                registry.model(key.upstream_key()).is_some(),
                "{key} has no entry under its upstream key"
            );
        }
    }
}
