// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Search service (`SearXNG`) configuration and settings management.

mod cmd;
mod paths;
mod service;
mod settings;

pub use cmd::{SearchFacts, SearchState, cmd_install, cmd_status, cmd_test, status_facts};
pub use paths::{search_container_name, search_dir, searxng_image};
pub use service::{start_service, stop_search_container};
pub use settings::{
    build_search_url, enable_search_in_config, is_search_configured, search_port_for,
    write_search_settings
};
