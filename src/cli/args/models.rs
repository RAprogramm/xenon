// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The arguments of the commands that work with the models.

use clap::{Subcommand, ValueEnum};

use crate::{
    cli::args::{
        DryRun, FieldsArgs, JsonOut, LimitArgs, NoInput,
        server::{EngineKnobs, NpuCommand}
    },
    registry::models::ModelKey
};

/// The model commands.
#[derive(Subcommand, Debug, Clone)]
pub enum ModelsCmd {
    /// List the main and NPU models in a grouped table.
    #[command(alias = "ls")]
    List {
        /// Which models to show.
        #[arg(value_enum, default_value = "all")]
        filter: ModelFilter,

        /// How to group the rows.
        #[arg(value_enum, long, default_value = "type")]
        group: GroupBy,

        /// How to sort the rows.
        #[arg(value_enum, long, default_value = "name")]
        sort: SortBy,

        /// Reverse the sort order.
        #[arg(long)]
        reverse: bool,

        /// Print only the model names, one per line.
        #[arg(long)]
        names_only: bool,

        /// Print one JSON document instead of the report.
        #[command(flatten)]
        json: JsonOut,

        /// Cut the items to the first N rows; the total still reports the whole
        /// list.
        #[command(flatten)]
        limit: LimitArgs,

        /// Keep only these fields of each item, as a comma-separated list.
        #[command(flatten)]
        fields: FieldsArgs
    },

    /// Add models from a Hugging Face author or a repository link.
    ///
    /// The source is scanned for repositories that carry models
    /// (a `.hgn` file); every one it finds joins the model list as an
    /// added model. The author comes out of a repository link on its own.
    ///
    /// `--dry-run` names the models a scan would add and writes no catalog.
    Add {
        /// The author (`owner`), the repository (`owner/repo`), or the full
        /// huggingface.co link to either.
        source: String,

        /// Keep the models that do not fit the machine memory as well.
        #[arg(long)]
        all: bool,

        /// Print what the scan would add and write no catalog.
        #[command(flatten)]
        dry_run: DryRun
    },

    /// Install a model: download the model files and pull the version.
    ///
    /// `--dry-run` names the folder, the download, and the pull, and leaves
    /// the machine as it is.
    Install {
        /// The model name from the list: a registry key or an added model.
        #[arg(add = crate::completions::available_model_completer())]
        model: String,

        /// Skip the confirmation.
        #[arg(long)]
        yes: bool,

        /// Print what the install would download and download nothing.
        #[command(flatten)]
        dry_run: DryRun,

        /// Refuse the confirmation instead of answering it with the default.
        #[command(flatten)]
        no_input: NoInput
    },

    /// Remove a model and delete its files.
    ///
    /// The model files leave this machine and the space they take is freed.
    /// `xenon model install` downloads them again.
    ///
    /// `--dry-run` names the folder and the space, and deletes nothing.
    #[command(alias = "delete", alias = "rm")]
    Remove {
        /// The model key or the name of an added model.
        #[arg(add = crate::completions::installed_model_completer())]
        model: String,

        /// Confirm the removal.
        #[arg(long)]
        yes: bool,

        /// Print what the removal would delete and delete nothing.
        #[command(flatten)]
        dry_run: DryRun,

        /// Refuse the confirmation instead of answering it with the default.
        #[command(flatten)]
        no_input: NoInput
    },

    /// Switch to a model: stop the current one and wait for the new one.
    ///
    /// Without a model the last used one starts; when nothing was used yet,
    /// the model table shows up so one can be picked.
    #[command(alias = "switch", alias = "change")]
    Use {
        /// The model key. An ambiguous name is rejected with the matches.
        #[arg(add = crate::completions::installed_model_completer())]
        model: Option<String>,

        /// Restart the model even when it already runs.
        #[arg(long)]
        force: bool,

        /// Run this process as the detached runner.
        #[arg(long, hide = true)]
        detach: bool,

        /// The options of this start.
        #[command(flatten)]
        engine: EngineKnobs
    },

    /// Restart the running or last used model.
    ///
    /// Without one the picker shows up, the same as `use` does.
    #[command(alias = "reload")]
    Restart,

    /// The NPU models: status, list, check, update, probe, serve,
    /// stop, autostart.
    #[command(subcommand)]
    Npu(NpuCommand),

    /// Report the models: what runs, what was used last, the files, the NPU
    /// models.
    Status(JsonOut),

    /// Name the model files this machine does not use: a second size of the
    /// model, a model nothing serves, the source a converter keeps beside the
    /// model, and an empty folder. Each with the space it takes.
    ///
    /// The report removes nothing.
    Unused {
        /// Print one JSON document instead of the report.
        #[command(flatten)]
        json: JsonOut,

        /// Cut the items to the first N rows; the total still reports the whole
        /// list.
        #[command(flatten)]
        limit: LimitArgs
    },

    /// Show what is known about a model: files, context, vision, and NPU
    /// models.
    #[command(alias = "info", alias = "show")]
    Detail {
        /// The model key or the number from the list.
        #[arg(add = crate::completions::installed_model_completer())]
        model: ModelKey,

        /// Print one JSON document instead of the report.
        #[command(flatten)]
        json: JsonOut
    }
}

/// Which models the list shows.
#[derive(Debug, Clone, PartialEq, Eq, ValueEnum)]
pub enum ModelFilter {
    /// Every model.
    All,
    /// The models on disk.
    Installed,
    /// The models that are not on disk.
    Available,
    /// The model that runs.
    Running,
    /// The models that run on the GPU.
    Gpu,
    /// The models that run on the NPU.
    Npu,
    /// The catalog published on Hugging Face.
    Remote
}

/// How the list groups the rows.
#[derive(Debug, Clone, ValueEnum)]
pub enum GroupBy {
    /// GPU models and NPU models.
    Type,
    /// By download size.
    Size,
    /// Alphabetically.
    Name,
    /// Running first, then installed, then available.
    Status
}

/// How the list sorts the rows.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SortBy {
    /// By name.
    Name,
    /// By size.
    Size,
    /// By status.
    Status,
    /// By the last use.
    LastUsed
}
