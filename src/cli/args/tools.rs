// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The arguments of the commands that work with the search service and the
//! integrations.

use clap::Subcommand;

use super::json::JsonOut;

/// The search commands.
#[derive(Subcommand, Debug, Clone)]
pub enum SearchCommand {
    /// Show the status of the search service.
    Status(JsonOut),
    /// Install and configure the search service.
    Install,
    /// Start the search service.
    Start,
    /// Stop the search service.
    Stop,
    /// Send a test query through the server.
    Test
}

/// The integration commands.
#[derive(Subcommand, Debug, Clone)]
pub enum IntegrationsCmd {
    /// Install the integrations for the tools found on this machine.
    Install,
    /// Report which integrations are present.
    Status,
    /// Point Claude Code at this server.
    Claude,
    /// Register the provider in the opencode configuration.
    Opencode {
        /// The action to perform.
        #[arg(value_enum, default_value = "sync")]
        action: OpencodeAction,

        /// The model key to remove.
        model: Option<String>
    }
}

/// The opencode integration actions.
#[derive(Debug, Clone, clap::ValueEnum)]
pub enum OpencodeAction {
    /// Register the provider and its stable model entry.
    Sync,
    /// Register the provider and make the stable entry active.
    Use,
    /// Remove a leftover model entry from the provider.
    Remove
}
