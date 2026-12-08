// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the search service.

use crate::cli::args::SearchCommand;
use crate::config::Config;
use crate::config::search::{
    cmd_install, cmd_status, cmd_test, start_service, stop_search_container,
};
use crate::error::AppResult;

/// Run the search command the caller chose.
///
/// # Errors
///
/// Returns an error when the search service action fails.
pub async fn run(config: &Config, cmd: SearchCommand) -> AppResult<()> {
    match cmd {
        SearchCommand::Status => {
            cmd_status(config).await?;
        }
        SearchCommand::Install => {
            cmd_install(config).await?;
        }
        SearchCommand::Start => {
            start_service(config).await?;
        }
        SearchCommand::Stop => {
            stop_search_container().await?;
        }
        SearchCommand::Test => {
            cmd_test(config).await?;
        }
    }
    Ok(())
}
