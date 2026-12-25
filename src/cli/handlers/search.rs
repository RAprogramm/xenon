// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The commands that work with the search service.

use crate::{
    cli::{
        args::SearchCommand,
        output::{print_json_result, search_status_document}
    },
    config::{
        Config,
        search::{
            cmd_install, cmd_status, cmd_test, start_service, status_facts, stop_search_container
        }
    },
    error::AppResult
};

/// Run the search command the caller chose.
///
/// # Errors
///
/// Returns an error when the search service action fails.
pub async fn run(config: &Config, cmd: SearchCommand) -> AppResult<()> {
    match cmd {
        SearchCommand::Status(json) => {
            if json.json {
                let document = status_facts(config).map(|facts| search_status_document(&facts));
                print_json_result(document)?;
            } else {
                cmd_status(config)?;
            }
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
