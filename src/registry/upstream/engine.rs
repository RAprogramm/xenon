// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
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
    /// The configured image carries a version newer than the newest stable
    /// the registry publishes; the text says so and names the version.
    Ahead(String),
    /// The registry was not asked recently enough to tell.
    NotChecked
}

impl EngineUpdate {
    /// The verdict text, when an update is available.
    #[must_use]
    pub fn available(self) -> Option<String> {
        match self {
            Self::Available(text) => Some(text),
            Self::Ahead(_) | Self::Current | Self::NotChecked => None
        }
    }

    /// The verdict text the reports print, when there is one to print.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Available(text) | Self::Ahead(text) => Some(text),
            Self::Current | Self::NotChecked => None
        }
    }
}

/// The two engine versions the update report prints.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineVersions {
    /// The version the configured image carries.
    pub current: Option<String>,
    /// The newest stable version the upstream publishes.
    pub latest:  Option<String>
}

impl EngineVersions {
    /// The verdict the two versions carry.
    ///
    /// A latest that is newer reads [`EngineUpdate::Available`] and names the
    /// version and the command that applies it; a current that is newer reads
    /// [`EngineUpdate::Ahead`]; the two reading equal reads
    /// [`EngineUpdate::Current`].
    ///
    /// # Arguments
    ///
    /// * `current` — the version the component carries.
    /// * `latest` — the newest version the upstream states.
    #[must_use]
    pub fn verdict_for(&self, current: &str, latest: &str) -> EngineUpdate {
        if version_compare(latest, current).is_gt() {
            EngineUpdate::Available(format!(
                "{latest} available — run `xenon upgrade --engine` to update"
            ))
        } else if version_compare(current, latest).is_gt() {
            EngineUpdate::Ahead(format!("ahead of stable (v{current})"))
        } else {
            EngineUpdate::Current
        }
    }

    /// The verdict these versions carry.
    ///
    /// A verdict needs both versions: without either one the answer says the
    /// engine was not checked rather than claiming it is current.
    #[must_use]
    pub fn verdict(&self) -> EngineUpdate {
        match (&self.current, &self.latest) {
            (Some(current), Some(latest)) => self.verdict_for(current, latest),
            _ => EngineUpdate::NotChecked
        }
    }
}

/// The engine versions read from one upstream registry answer: what the
/// configured image carries and what that registry publishes.
///
/// Either side stays `None` when nothing answers it: the local image when
/// the image carries no readable version, the latest when the registry
/// publishes no stable tag.
///
/// # Arguments
///
/// * `config` — the configuration the image reference comes from.
/// * `registry` — the upstream registry answer to read the latest tag from.
#[must_use]
pub fn engine_versions_from(
    config: &crate::config::Config,
    registry: &super::model::UpstreamRegistry
) -> EngineVersions {
    let current = config.halogen_image.as_deref().and_then(|image| {
        image_version_local(image)
            .ok()
            .or_else(|| image_version(image).ok())
    });
    EngineVersions {
        current,
        latest: registry.latest_stable_version()
    }
}

/// The engine versions: what the configured image carries and what the
/// upstream publishes.
///
/// Either side stays `None` when nothing answers it: the local image when
/// the image carries no readable version, the latest when the cache is not
/// fresh or publishes no stable tag.
///
/// # Arguments
///
/// * `config` — the configuration the image reference comes from.
#[must_use]
pub fn engine_versions(config: &crate::config::Config) -> EngineVersions {
    let current = config.halogen_image.as_deref().and_then(|image| {
        image_version_local(image)
            .ok()
            .or_else(|| image_version(image).ok())
    });
    EngineVersions {
        current,
        latest: fresh_cache().and_then(|cache| cache.latest_stable_version())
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
    engine_versions(config).verdict()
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

/// The newer stable version the upstream publishes over the version the
/// image carries.
///
/// The answer comes from the cached upstream answer, the same source the
/// update command and the desktop note read. `None` when the cache is not
/// fresh or the upstream publishes nothing newer, so the upgrade has no move
/// to make and the configured tag stands.
///
/// # Arguments
///
/// * `current` — the image the configuration names.
#[must_use]
pub fn newer_stable_version(current: &str) -> Option<String> {
    let latest = fresh_cache().and_then(|cache| cache.latest_stable_version())?;
    publishes_newer(&latest, current).then_some(latest)
}

/// Whether the upstream publishes a stable version newer than the version
/// the image carries.
///
/// A numeric tag names the version it carries. An unknown version counts as
/// older, so a moving tag such as `latest` moves.
///
/// # Arguments
///
/// * `published` — the newest stable tag the upstream publishes.
/// * `current` — the image the configuration names.
fn publishes_newer(published: &str, current: &str) -> bool {
    image_version(current)
        .ok()
        .is_none_or(|current| version_compare(published, &current).is_gt())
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
    if let Some(latest) = latest
        && let Err(error) = set_notified_engine(&latest)
    {
        tracing::warn!("the engine update note could not be recorded: {error}");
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

    #[test]
    fn the_verdict_reads_both_directions() {
        let ahead = EngineVersions {
            current: Some("0.25.0".to_string()),
            latest:  Some("0.23.8".to_string())
        };
        assert_eq!(
            ahead.verdict(),
            EngineUpdate::Ahead("ahead of stable (v0.25.0)".to_string()),
            "a local image newer than stable is ahead, not an update"
        );
        let behind = EngineVersions {
            current: Some("0.23.8".to_string()),
            latest:  Some("0.25.0".to_string())
        };
        assert!(
            matches!(behind.verdict(), EngineUpdate::Available(_)),
            "a newer upstream version is an available update"
        );
        let same = EngineVersions {
            current: Some("0.23.8".to_string()),
            latest:  Some("0.23.8".to_string())
        };
        assert_eq!(same.verdict(), EngineUpdate::Current);
    }

    #[test]
    fn a_published_newer_stable_moves_the_upgrade() {
        assert!(publishes_newer("0.23.11", "ghcr.io/x:0.23.10"));
        assert!(!publishes_newer("0.23.10", "ghcr.io/x:0.23.10"));
        assert!(!publishes_newer("0.23.9", "ghcr.io/x:0.23.10"));
    }
}
