// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Unified config field handling — each field group provides static methods.

pub mod alias;
pub mod cache;
pub mod context;
pub mod core;
pub mod disk;
pub mod image;
pub mod model;
pub mod network;
pub mod npu;
pub mod policy;
pub mod speed;
pub mod thinking;

use std::path::PathBuf;

use crate::{
    config::Config,
    error::{AppError, AppResult}
};

/// Helper to parse a boolean value.
#[must_use]
pub fn parse_bool(value: &str) -> bool {
    matches!(value, "1" | "true" | "yes" | "on")
}

/// Helper to parse a numeric value.
///
/// # Errors
///
/// Returns an error when the value cannot be parsed.
pub fn parse_number<T: std::str::FromStr>(
    path: &str,
    raw: &str,
    field: &str,
    expected: &str
) -> AppResult<T> {
    raw.parse::<T>().map_err(|_| AppError::ConfigInvalid {
        path:   path.to_string(),
        reason: format!("{field} must be a {expected}, got: {raw}")
    })
}

/// Helper to set a string field.
#[must_use]
pub fn set_string(field: &mut Option<String>, value: &str) -> bool {
    *field = Some(value.to_string());
    true
}

/// Helper to set a [`PathBuf`] field.
#[must_use]
pub fn set_pathbuf(field: &mut Option<PathBuf>, value: &str) -> bool {
    *field = Some(PathBuf::from(value));
    true
}

/// Helper to set a numeric field.
///
/// # Errors
///
/// Returns an error when the value cannot be parsed.
pub fn set_number<T: std::str::FromStr + 'static>(
    field: &mut Option<T>,
    path: &str,
    raw: &str,
    field_name: &str,
    expected: &str
) -> AppResult<bool> {
    *field = Some(parse_number(path, raw, field_name, expected)?);
    Ok(true)
}

/// Helper to set a boolean field.
#[must_use]
pub fn set_bool(field: &mut Option<bool>, value: &str) -> bool {
    *field = Some(parse_bool(value));
    true
}

/// Helper to get a string field.
#[must_use]
pub fn get_string(field: &Option<String>) -> Option<String> {
    field.clone()
}

/// Helper to get a [`PathBuf`] field.
#[must_use]
pub fn get_pathbuf(field: &Option<PathBuf>) -> Option<String> {
    field.as_ref().map(|v| v.display().to_string())
}

/// Helper to get a numeric field.
#[must_use]
pub fn get_number<T: ToString>(field: &Option<T>) -> Option<String> {
    field.as_ref().map(ToString::to_string)
}

/// Helper to get a boolean field.
#[must_use]
pub fn get_bool(field: &Option<bool>) -> Option<String> {
    field.as_ref().map(ToString::to_string)
}

/// Every setting key the field groups know.
#[must_use]
pub fn all_keys() -> Vec<&'static str> {
    let mut keys = Vec::new();
    for group in [
        crate::config::fields::core::CoreFields::keys,
        crate::config::fields::alias::AliasFields::keys,
        crate::config::fields::network::NetworkFields::keys,
        crate::config::fields::model::ModelFields::keys,
        crate::config::fields::policy::PolicyFields::keys,
        crate::config::fields::thinking::ThinkingFields::keys,
        crate::config::fields::image::ImageFields::keys,
        crate::config::fields::context::ContextFields::keys,
        crate::config::fields::cache::CacheFields::keys,
        crate::config::fields::speed::SpeedFields::keys,
        crate::config::fields::npu::NpuFields::keys,
        crate::config::fields::disk::DiskFields::keys
    ] {
        for key in group() {
            if !keys.contains(key) {
                keys.push(key);
            }
        }
    }
    keys
}

/// Try to set a key in all field groups.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
pub fn try_set_all(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    if crate::config::fields::core::CoreFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::alias::AliasFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::network::NetworkFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::model::ModelFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::policy::PolicyFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::thinking::ThinkingFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::image::ImageFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::context::ContextFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::cache::CacheFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::speed::SpeedFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::npu::NpuFields::set(config, key, value, path)? {
        return Ok(true);
    }
    if crate::config::fields::disk::DiskFields::set(config, key, value, path)? {
        return Ok(true);
    }
    Ok(false)
}

/// Try to get a key from all field groups.
#[must_use]
pub fn try_get_all(config: &Config, key: &str) -> Option<String> {
    if let Some(v) = crate::config::fields::core::CoreFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::alias::AliasFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::network::NetworkFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::model::ModelFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::policy::PolicyFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::thinking::ThinkingFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::image::ImageFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::context::ContextFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::cache::CacheFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::speed::SpeedFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::npu::NpuFields::get(config, key) {
        return Some(v);
    }
    if let Some(v) = crate::config::fields::disk::DiskFields::get(config, key) {
        return Some(v);
    }
    None
}
