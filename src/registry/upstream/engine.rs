// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The engine update the upstream registry carries over the configured image.

use super::cache::fresh_cache;

/// What the upstream registry says about the engine image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineUpdate {
    /// The configured image is the newest the registry publishes.
    Current,
    /// The registry publishes a newer image; the text names it and the command.
    Available(String),
    /// The registry was not asked recently enough to tell.
    NotChecked,
}

impl EngineUpdate {
    /// The verdict text, when an update is available.
    #[must_use]
    pub fn available(self) -> Option<String> {
        match self {
            Self::Available(text) => Some(text),
            Self::Current | Self::NotChecked => None,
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
    let Some(current) = crate::config::images::image_version_local(image)
        .ok()
        .or_else(|| crate::config::images::image_version(image).ok())
    else {
        return EngineUpdate::NotChecked;
    };
    let Some(latest) = cached.latest_stable_version() else {
        return EngineUpdate::NotChecked;
    };

    if crate::config::images::version_compare(&latest, &current).is_gt() {
        EngineUpdate::Available(format!(
            "{latest} available — run `xenon upgrade --engine` to update"
        ))
    } else {
        EngineUpdate::Current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
