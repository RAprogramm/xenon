// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The table of the setting groups: which keys each group owns and how the
//! whole table reads and writes one key.

use super::{
    alias, behavior, cache, context, core, disk, image, loom, model, network, npu, policy,
    session, speed, stability, thinking, voice, widget
};
use crate::{config::Config, error::AppResult};

/// One group of settings: the keys it owns and how it reads and writes them.
pub struct Group {
    /// The keys the group owns.
    pub keys: fn() -> &'static [&'static str],
    /// Writes one key of the group.
    pub set:  fn(&mut Config, &str, &str, &str) -> AppResult<bool>,
    /// Reads one key of the group.
    pub get:  fn(&Config, &str) -> Option<String>
}

/// Every group of settings, in the order the settings are read.
///
/// A key belongs to exactly one group; the test over the groups keeps it so.
pub const GROUPS: [Group; 18] = [
    Group {
        keys: core::CoreFields::keys,
        set:  core::CoreFields::set,
        get:  core::CoreFields::get
    },
    Group {
        keys: behavior::BehaviorFields::keys,
        set:  behavior::BehaviorFields::set,
        get:  behavior::BehaviorFields::get
    },
    Group {
        keys: alias::AliasFields::keys,
        set:  alias::AliasFields::set,
        get:  alias::AliasFields::get
    },
    Group {
        keys: network::NetworkFields::keys,
        set:  network::NetworkFields::set,
        get:  network::NetworkFields::get
    },
    Group {
        keys: model::ModelFields::keys,
        set:  model::ModelFields::set,
        get:  model::ModelFields::get
    },
    Group {
        keys: policy::PolicyFields::keys,
        set:  policy::PolicyFields::set,
        get:  policy::PolicyFields::get
    },
    Group {
        keys: thinking::ThinkingFields::keys,
        set:  thinking::ThinkingFields::set,
        get:  thinking::ThinkingFields::get
    },
    Group {
        keys: image::ImageFields::keys,
        set:  image::ImageFields::set,
        get:  image::ImageFields::get
    },
    Group {
        keys: loom::LoomFields::keys,
        set:  loom::LoomFields::set,
        get:  loom::LoomFields::get
    },
    Group {
        keys: context::ContextFields::keys,
        set:  context::ContextFields::set,
        get:  context::ContextFields::get
    },
    Group {
        keys: cache::CacheFields::keys,
        set:  cache::CacheFields::set,
        get:  cache::CacheFields::get
    },
    Group {
        keys: speed::SpeedFields::keys,
        set:  speed::SpeedFields::set,
        get:  speed::SpeedFields::get
    },
    Group {
        keys: npu::NpuFields::keys,
        set:  npu::NpuFields::set,
        get:  npu::NpuFields::get
    },
    Group {
        keys: disk::DiskFields::keys,
        set:  disk::DiskFields::set,
        get:  disk::DiskFields::get
    },
    Group {
        keys: stability::StabilityFields::keys,
        set:  stability::StabilityFields::set,
        get:  stability::StabilityFields::get
    },
    Group {
        keys: session::SessionFields::keys,
        set:  session::SessionFields::set,
        get:  session::SessionFields::get
    },
    Group {
        keys: widget::WidgetFields::keys,
        set:  widget::WidgetFields::set,
        get:  widget::WidgetFields::get
    },
    Group {
        keys: voice::VoiceFields::keys,
        set:  voice::VoiceFields::set,
        get:  voice::VoiceFields::get
    }
];

/// Every setting key the field groups know.
#[must_use]
pub fn all_keys() -> Vec<&'static str> {
    GROUPS
        .iter()
        .flat_map(|group| (group.keys)())
        .copied()
        .collect()
}

/// Whether the settings table knows a key.
///
/// A key a group owns answers true whether or not it carries a value, so a
/// reader tells a setting the file leaves out from one no setting names. The
/// shorthand keys belong to their group and answer here too.
#[must_use]
pub fn known(key: &str) -> bool {
    GROUPS.iter().any(|group| (group.keys)().contains(&key))
}

/// Try to set a key in all field groups.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
pub fn try_set_all(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    for group in GROUPS {
        if (group.set)(config, key, value, path)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Try to get a key from all field groups.
#[must_use]
pub fn try_get_all(config: &Config, key: &str) -> Option<String> {
    GROUPS.iter().find_map(|group| (group.get)(config, key))
}
