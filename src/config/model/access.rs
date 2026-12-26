// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The accessors over the configuration: how a key reads, writes, and
//! validates itself.

use std::{
    env::var,
    path::{Path, PathBuf}
};

use super::Config;
use crate::{
    cli::output::warn,
    config::{fields, loader},
    error::{AppError, AppResult}
};
impl Config {
    /// Build the configuration from the environment alone.
    ///
    /// A machine may run the engine with environment variables and no file.
    /// Every key the file can hold has an environment twin, so the values are
    /// read from the environment and the defaults fill the rest. An empty
    /// variable reads as unset, the way the file loader reads it. The
    /// environment of the session that runs the command is the one that
    /// counts.
    ///
    /// # Returns
    ///
    /// The configuration the environment describes.
    ///
    /// # Errors
    ///
    /// Returns the first error from setting a field.
    pub fn from_environment() -> AppResult<Self> {
        let mut config = Self::default();
        for key in fields::all_keys() {
            let Ok(value) = var(key) else {
                continue;
            };
            if value.is_empty() {
                continue;
            }
            loader::set_config_field(&mut config, key, &value, "environment")?;
        }
        Ok(config)
    }

    /// Load config from file with environment variable precedence.
    ///
    /// The strict entry: an unknown key fails the load. The machine-level
    /// file loads through [`Config::load_ignoring_unknown_keys`] instead —
    /// a key this build cannot use warns and is skipped.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn load(path: &Path) -> AppResult<Self> {
        loader::load_config(path)
    }

    /// Load config, warning on unknown keys instead of failing.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn load_ignoring_unknown_keys(path: &Path) -> AppResult<Self> {
        loader::load_config_ignoring_unknown_keys(path)
    }

    /// The value of a setting with precedence: env var > config file > default.
    ///
    /// An env var that holds no value this key takes warns and loses to the
    /// file, the way the file loader reads a bad line.
    pub fn resolved_value<T>(&self, key: &str, env_key: &str, default: T) -> T
    where
        T: std::str::FromStr,
        T::Err: std::fmt::Display
    {
        if let Ok(val) = var(env_key)
            && !val.is_empty()
        {
            match val.parse() {
                Ok(parsed) => return parsed,
                Err(error) => warn(&format!(
                    "Environment variable {env_key} holds a value this key does not take — it was left out: {error}"
                ))
            }
        }
        self.configured_value(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    /// The value of a string setting with precedence.
    #[must_use]
    pub fn resolved_string(&self, key: &str, env_key: &str, default: &str) -> String {
        if let Ok(val) = var(env_key)
            && !val.is_empty()
        {
            return val;
        }
        self.configured_value(key)
            .unwrap_or_else(|| default.to_string())
    }

    /// The host local clients use to reach the server.
    ///
    /// A wildcard bind address is mapped to loopback; a configured address is
    /// kept as it is.
    #[must_use]
    pub fn client_host(&self) -> String {
        match self.bind_host.as_deref() {
            None | Some("" | "0.0.0.0" | "::") => "127.0.0.1".to_string(),
            Some(host) => host.to_string()
        }
    }

    /// The port the engine answers on when the configuration names none.
    pub const DEFAULT_PORT: u16 = 8731;

    /// The port the server listens on.
    #[must_use]
    pub fn server_port(&self) -> u16 {
        self.resolved_value::<u16>("PORT", "PORT", Self::DEFAULT_PORT)
    }

    /// The key clients present, empty when the server answers without one.
    #[must_use]
    pub fn api_key_or_empty(&self) -> String {
        self.halogen_api_key.clone().unwrap_or_default()
    }

    /// The value of a bool setting with precedence.
    ///
    /// An env var that holds no word this key takes warns and loses to the
    /// file, the way the file loader reads a bad line.
    #[must_use]
    pub fn resolved_bool(&self, key: &str, env_key: &str, default: bool) -> bool {
        if let Ok(val) = var(env_key)
            && !val.is_empty()
        {
            let parsed = match val.as_str() {
                "1" | "true" | "yes" | "on" => Some(true),
                "0" | "false" | "no" | "off" => Some(false),
                _ => None
            };
            if let Some(parsed) = parsed {
                return parsed;
            }
            warn(&format!(
                "Environment variable {env_key} holds a value this key does not take — it was left out"
            ));
        }
        self.configured_value(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    fn configured_value(&self, key: &str) -> Option<String> {
        fields::try_get_all(self, key)
    }

    fn config_invalid(&self, reason: &str) -> AppError {
        AppError::ConfigInvalid {
            path:   self
                .source_path
                .as_ref()
                .map_or_default(|p| p.display().to_string()),
            reason: reason.to_string()
        }
    }

    /// The engine image the configuration names.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration holds no image.
    pub fn configured_image(&self) -> AppResult<String> {
        self.halogen_image
            .clone()
            .ok_or_else(|| self.config_invalid("HALOGEN_IMAGE not set"))
    }

    /// The weights folder the configuration names.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration holds no folder.
    pub fn configured_models_dir(&self) -> AppResult<PathBuf> {
        self.models_dir
            .clone()
            .ok_or_else(|| self.config_invalid("MODELS_DIR not set"))
    }

    /// The file the configuration was read from.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration names no file.
    pub fn configured_source_path(&self) -> AppResult<&Path> {
        self.source_path
            .as_deref()
            .ok_or_else(|| AppError::ConfigInvalid {
                path:   "unknown".to_string(),
                reason: "the configuration has no source path".to_string()
            })
    }

    /// Validate required fields for server start.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn validate_for_start(&self) -> AppResult<()> {
        self.configured_image()?;
        if self.port.is_none() {
            return Err(self.config_invalid("PORT not set"));
        }
        if self.bind_host.is_none() {
            return Err(self.config_invalid("BIND_HOST not set"));
        }
        Ok(())
    }
}
