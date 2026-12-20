// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The engine update the upstream registry carries over the configured image.

use super::cache::fresh_cache;
use crate::{
    config::{
        images::{image_version, image_version_local, version_compare},
        source_path,
        state::{notified_engine, set_notified_engine}
    },
    notify::notify
};

/// What the upstream registry says about the engine image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineUpdate {
    /// The configured image is the newest the registry publishes.
    Current,
    /// The registry publishes a newer image; the text names it and the command.
    Available(String),
    /// The registry was not asked recently enough to tell.
    NotChecked
}

impl EngineUpdate {
    /// The verdict text, when an update is available.
    #[must_use]
    pub fn available(self) -> Option<String> {
        match self {
            Self::Available(text) => Some(text),
            Self::Current | Self::NotChecked => None
        }
    }
}

/// The engine update the upstream registry carries over the configured image.
///
/// The cache must be fresh: a stale cache would answer from old data, so the
/// answer says it was not checked instead of claiming the image is current.
///
/// # Arguments
///
/// * `config` — the configuration the image reference comes from.
#[must_use]
pub fn engine_update(config: &crate::config::Config) -> EngineUpdate {
    let Some(cached) = fresh_cache() else {
        return EngineUpdate::NotChecked;
    };
    let Some(image) = config.halogen_image.as_deref() else {
        return EngineUpdate::NotChecked;
    };
    let Some(current) = image_version_local(image)
        .ok()
        .or_else(|| image_version(image).ok())
    else {
        return EngineUpdate::NotChecked;
    };
    let Some(latest) = cached.latest_stable_version() else {
        return EngineUpdate::NotChecked;
    };
    if version_compare(&latest, &current).is_gt() {
        EngineUpdate::Available(format!(
            "{latest} available — run `xenon upgrade --engine` to update"
        ))
    } else {
        EngineUpdate::Current
    }
}

/// Whether the desktop still needs the note about this version.
#[must_use]
pub fn notify_due(latest: Option<&str>, notified: Option<&str>) -> bool {
    match (latest, notified) {
        (Some(latest), Some(notified)) => latest != notified,
        (Some(_), None) => true,
        (None, _) => false
    }
}

/// Notify the desktop when the upstream publishes a newer engine than the
/// configuration pins.
///
/// Fires from the background refresh, once per version: the state remembers
/// the version the desktop was last told about.
pub fn notify_engine_update_if_new() {
    let path = source_path();
    if !path.exists() {
        return;
    }
    let Ok(config) = crate::config::Config::load_ignoring_unknown_keys(&path) else {
        return;
    };
    let EngineUpdate::Available(text) = engine_update(&config) else {
        return;
    };
    let latest = fresh_cache().and_then(|cache| cache.latest_stable_version());
    if !notify_due(latest.as_deref(), notified_engine().as_deref()) {
        return;
    }
    notify("Xenon", &format!("Engine update: {text}"));
    if let Some(latest) = latest {
        let _ = set_notified_engine(&latest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_fires_once_per_version() {
        assert!(notify_due(Some("0.24.0"), None), "a first note is due");
        assert!(!notify_due(Some("0.24.0"), Some("0.24.0")), "no repeat");
        assert!(
            notify_due(Some("0.25.0"), Some("0.24.0")),
            "a new version notes again"
        );
        assert!(!notify_due(None, None), "no upstream answer, no note");
        assert!(
            !notify_due(None, Some("0.24.0")),
            "no upstream answer, no note"
        );
    }

    #[test]
    fn only_an_available_update_carries_text() {
        assert_eq!(EngineUpdate::Current.available(), None);
        assert_eq!(EngineUpdate::NotChecked.available(), None);
        assert_eq!(
            EngineUpdate::Available("0.24.0 available".to_string()).available(),
            Some("0.24.0 available".to_string())
        );
    }
}
