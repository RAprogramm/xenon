// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Search service (`SearXNG`) configuration and settings management.

mod cmd;
mod paths;
mod service;
mod settings;

pub use cmd::{cmd_install, cmd_status, cmd_test};
pub use paths::{
    min_search_version, search_container_name, search_dir, search_secret_path, searxng_image
};
pub use service::{start_service, stop_search_container};
pub use settings::{
    build_search_url, enable_search_in_config, is_search_configured, migrate_search_settings,
    search_configured, write_search_settings
};
