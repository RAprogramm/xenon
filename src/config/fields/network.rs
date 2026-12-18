// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Network config fields — server address, web search, API key file, engine,
//! access log, CORS.

use crate::{
    config::{
        Config,
        fields::{get_number, get_string, set_number, set_string}
    },
    error::AppResult
};

pub struct NetworkFields;

impl NetworkFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_API_PORT",
            "HALOGEN_WEB_SEARCH_URL",
            "HALOGEN_API_KEY_FILE",
            "HALOGEN_PORT",
            "HALOGEN_BIND",
            "HALOGEN_ENGINE",
            "HALOGEN_ACCESS_LOG",
            "HALOGEN_CORS_ALLOW_ORIGINS",
            "HALOGEN_CORS_ALLOW_HEADERS"
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_API_PORT" => set_number(
                &mut config.halogen_api_port,
                path,
                value,
                "HALOGEN_API_PORT",
                "u16"
            ),
            "HALOGEN_PORT" => {
                set_number(&mut config.halogen_port, path, value, "HALOGEN_PORT", "u16")
            }
            "HALOGEN_WEB_SEARCH_URL" => Ok(set_string(&mut config.halogen_web_search_url, value)),
            "HALOGEN_API_KEY_FILE" => Ok(set_string(&mut config.halogen_api_key_file, value)),
            "HALOGEN_BIND" => Ok(set_string(&mut config.halogen_bind, value)),
            "HALOGEN_ENGINE" => Ok(set_string(&mut config.halogen_engine, value)),
            "HALOGEN_ACCESS_LOG" => Ok(set_string(&mut config.halogen_access_log, value)),
            "HALOGEN_CORS_ALLOW_ORIGINS" => {
                Ok(set_string(&mut config.halogen_cors_allow_origins, value))
            }
            "HALOGEN_CORS_ALLOW_HEADERS" => {
                Ok(set_string(&mut config.halogen_cors_allow_headers, value))
            }
            _ => Ok(false)
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_API_PORT" => get_number(&config.halogen_api_port),
            "HALOGEN_PORT" => get_number(&config.halogen_port),
            "HALOGEN_WEB_SEARCH_URL" => get_string(&config.halogen_web_search_url),
            "HALOGEN_API_KEY_FILE" => get_string(&config.halogen_api_key_file),
            "HALOGEN_BIND" => get_string(&config.halogen_bind),
            "HALOGEN_ENGINE" => get_string(&config.halogen_engine),
            "HALOGEN_ACCESS_LOG" => get_string(&config.halogen_access_log),
            "HALOGEN_CORS_ALLOW_ORIGINS" => get_string(&config.halogen_cors_allow_origins),
            "HALOGEN_CORS_ALLOW_HEADERS" => get_string(&config.halogen_cors_allow_headers),
            _ => None
        }
    }
}
