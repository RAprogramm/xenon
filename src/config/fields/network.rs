// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Network config fields — server address, web search, API key file, engine,
//! access log, CORS.

use crate::config::{
    Config,
    fields::{number_text, set_number, set_string, string_text}
};

config_group! {
    NetworkFields {
        "HALOGEN_API_PORT" : u16 => halogen_api_port,
        "HALOGEN_WEB_SEARCH_URL" : string => halogen_web_search_url,
        "HALOGEN_API_KEY_FILE" : string => halogen_api_key_file,
        "HALOGEN_PORT" : u16 => halogen_port,
        "HALOGEN_BIND" : string => halogen_bind,
        "HALOGEN_ENGINE" : string => halogen_engine,
        "HALOGEN_ACCESS_LOG" : string => halogen_access_log,
        "HALOGEN_CORS_ALLOW_ORIGINS" : string => halogen_cors_allow_origins,
        "HALOGEN_CORS_ALLOW_HEADERS" : string => halogen_cors_allow_headers,
    }
}
