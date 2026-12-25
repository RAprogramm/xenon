// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The arguments of the commands that work with the server.

use clap::{Args, Subcommand, ValueEnum};

use super::json::JsonOut;

/// The arguments of the status command.
#[derive(Args, Debug, Clone, Default)]
pub struct StatusArgs {
    /// Show detailed metrics.
    #[arg(long, short)]
    pub detailed: bool,

    /// Watch mode: refresh the status every given number of seconds.
    #[arg(long, short = 'w', value_name = "SECONDS")]
    pub watch: Option<u64>,

    /// Print one JSON document instead of the report. Watch mode does not
    /// apply.
    #[command(flatten)]
    pub json: JsonOut
}

/// The knobs of one engine start: where the output goes and how the KV
/// cache runs.
#[derive(Args, Debug, Clone, Copy, Default)]
pub struct EngineKnobs {
    /// Detach the Halogen Flash output from the terminal; the log file is
    /// written either way.
    #[arg(long)]
    pub log: bool,

    /// Use the 8-bit KV cache for this start.
    #[arg(long)]
    pub lowvram: bool
}

/// The NPU commands.
#[derive(Subcommand, Debug, Clone)]
pub enum NpuCommand {
    /// Show the NPU status: device, configured models, loaded models.
    Status,
    /// List every NPU model the image can serve: image generation,
    /// embeddings, speech, and decisions.
    List,
    /// Check the models against the manifest.
    Check {
        /// The model ids to check.
        #[arg(value_delimiter = ',')]
        ids: Vec<String>
    },
    /// Fetch the missing or incorrect model files.
    #[command(alias = "fetch")]
    Update {
        /// The model ids to fetch.
        #[arg(value_delimiter = ',')]
        ids: Vec<String>
    },
    /// Probe the loaded models with live API calls and show the timings.
    Probe,
    /// Check the host gates: IOMMU and fabric clock.
    #[command(name = "host-check")]
    HostCheck,
    /// Install the host fixes. Needs root.
    #[command(name = "host-install")]
    HostInstall,
    /// Serve the NPU models only — image generation, embeddings, speech —
    /// without the big model.
    Serve,
    /// Stop one NPU model: drop it from the named list and reload.
    Stop {
        /// The model id to stop.
        model: String
    },
    /// Manage the autostart at login.
    Autostart {
        /// The action to perform.
        #[arg(value_enum, default_value = "status")]
        action: AutostartAction
    }
}

/// The autostart actions.
#[derive(Debug, Clone, ValueEnum)]
pub enum AutostartAction {
    /// Turn the autostart on.
    On,
    /// Turn the autostart off.
    Off,
    /// Report whether the autostart is on.
    Status
}
