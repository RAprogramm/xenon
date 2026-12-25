// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The arguments of the commands that work with the search service and the
//! development tools.

use clap::{Subcommand, ValueEnum};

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

/// The development commands.
#[derive(Subcommand, Debug, Clone)]
pub enum DevCmd {
    /// Run every check this repository has.
    Check {
        /// Also run the gates that compare the generated files with the
        /// history.
        #[arg(long)]
        full: bool
    },
    /// Rebuild the command table in README.md.
    Readme {
        /// Report whether the table matches instead of writing it.
        #[arg(long)]
        check: bool
    },
    /// Rewrite the plugin command descriptions from the CLI definition.
    Sync {
        /// Report whether the descriptions match instead of writing them.
        #[arg(long)]
        check: bool
    },
    /// Rebuild CHANGELOG.md from the committed history.
    Changelog,
    /// Build the release binary and install it into ~/.local/bin.
    Install,
    /// Bump the plugin version and regenerate the generated files.
    Release {
        /// The version change: auto (from the commits since the last tag),
        /// patch, minor, major, or x.y.z.
        #[arg(default_value = "auto")]
        bump: String,

        /// Skip the check run at the end.
        #[arg(long)]
        skip_checks: bool
    },
    /// Manage the git hooks.
    Hooks {
        /// The action to perform.
        #[arg(value_enum, default_value = "status")]
        action: HooksAction
    },
    /// Run the work CI does after a push to the main branch.
    #[command(hide = true)]
    Ci,
    /// Run the pre-push gate.
    #[command(hide = true)]
    Prepush
}

/// The hook actions.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum HooksAction {
    /// Link the hooks to this binary.
    Install,
    /// Remove the links this binary made.
    Uninstall,
    /// Report which hooks point at this binary.
    Status
}
