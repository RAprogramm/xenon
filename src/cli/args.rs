// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! CLI argument definitions — ergonomic, unified structure.

pub mod dry_run;
pub mod json;
pub mod models;
pub mod no_input;
pub mod server;
pub mod shells;
pub mod tools;

use clap::{
    Parser, Subcommand, ValueEnum,
    builder::styling::{AnsiColor, Effects, Styles}
};
pub use dry_run::DryRun;
pub use json::{FieldsArgs, JsonOut, LimitArgs};
pub use models::{GroupBy, ModelFilter, ModelsCmd, SortBy};
pub use no_input::NoInput;
pub use server::{AutostartAction, EngineKnobs, NpuCommand, StatusArgs};
pub use shells::{CompletionsAction, ShellKind};
pub use tools::{DevCmd, HooksAction, IntegrationsCmd, OpencodeAction, SearchCommand};

#[derive(Parser, Debug)]
#[command(
    name = "xenon",
    styles = CLI_STYLES,
    version,
    about = "Xenon — manage Qwen3.8-Flash-Next server and models on AMD Strix Halo",
    long_about = "Complete management for Halogen Flash and its models.\n\nValidated on AMD Ryzen AI Max+ 395 (128 GB) with Radeon 8060S GPU + Ryzen AI NPU.\n\nDefault command (no args) shows server status.",
    after_help = "Exit codes: 0 the command worked, 2 a usage error, 3 an argument that does not fit, 4 a model, a file, or a tool that does not exist, 5 the server is not running, 6 the machine cannot run it, 7 the network failed, 8 no permission."
)]
pub struct Cli {
    /// The command to run. Without it, the status is shown.
    #[command(subcommand)]
    pub command: Option<Commands>
}

/// The palette of the help and the errors: cargo-grade, brand green.
pub(crate) const CLI_STYLES: Styles = Styles::styled()
    .header(AnsiColor::Green.on_default().effects(Effects::BOLD))
    .usage(AnsiColor::Green.on_default().effects(Effects::BOLD))
    .literal(AnsiColor::Cyan.on_default().effects(Effects::BOLD))
    .placeholder(AnsiColor::Cyan.on_default())
    .error(AnsiColor::Red.on_default().effects(Effects::BOLD))
    .valid(AnsiColor::Green.on_default().effects(Effects::BOLD))
    .invalid(AnsiColor::Yellow.on_default().effects(Effects::BOLD));

/// Every command the binary understands.
#[derive(Subcommand, Debug, Clone)]
pub enum Commands {
    /// Show the status: the server, the machine, and the models.
    ///
    /// The report names the CLI itself, the machine, the server, and every
    /// model the server serves, each with the state it is in and the memory
    /// it takes.
    Status(StatusArgs),

    /// Start the server with the last used model.
    ///
    /// The last used model loads with the server. With no model used yet the
    /// server comes up empty; load one with `xenon model use <model>`.
    Start,

    /// Stop the server and all models on it.
    ///
    /// The search service stops too. The server comes back with
    /// `xenon model use <model>`.
    Stop,

    /// Manage the models: list, install, remove, switch.
    ///
    /// The NPU models carry the small jobs: image generation, embeddings,
    /// and speech. They live under `xenon model npu`.
    #[command(subcommand, name = "model", alias = "models")]
    Model(ModelsCmd),

    /// Manage the web search service.
    #[command(subcommand)]
    Search(SearchCommand),

    /// Show what this machine is and whether it can run Halogen Flash.
    System(JsonOut),

    /// Check this machine and set up Xenon when it is missing.
    ///
    /// The machine report comes first; when the settings or the model files
    /// are missing, the bootstrap runs: the configuration, the Halogen Flash
    /// version, the model files, the integrations.
    #[command(alias = "setup")]
    Init {
        /// Use the smaller ht43 model instead of v2.
        #[arg(long)]
        lowvram: bool,

        /// Bootstrap without the questions.
        #[arg(long)]
        yes: bool,

        /// Refuse the questions of the bootstrap.
        #[command(flatten)]
        no_input: NoInput
    },

    /// Show the versions and the last update dates.
    Version(JsonOut),

    /// Run the host checks a start depends on.
    ///
    /// The checks cover the kernel, KFD SVM, firmware, the memory carve-out,
    /// GTT, memlock, IOMMU, the NPU, and the client alias.
    Doctor(JsonOut),

    /// Work with the named presets.
    ///
    /// A preset is a model, its memory shape, and the NPU set that applies
    /// on the next start.
    #[command(subcommand, name = "preset")]
    Preset(PresetCmd),

    /// Check what is new in the CLI, Halogen Flash, and the models.
    ///
    /// The command refreshes the upstream registry cache, then reports what
    /// is new in the CLI, Halogen Flash, the models on disk, and the NPU
    /// models the configuration names. Nothing is downloaded or replaced.
    Update,

    /// Apply the updates the update command found.
    ///
    /// Without a scope flag every part comes up to date, the CLI binary
    /// included. Upgrading stops Halogen Flash while it works.
    #[command(alias = "refresh")]
    Upgrade {
        /// Update Halogen Flash only.
        #[arg(long)]
        engine: bool,

        /// Update the model files only.
        #[arg(long)]
        models: bool,

        /// Fetch the missing NPU models only.
        #[arg(long)]
        npu: bool,

        /// Rebuild and install the xenon binary only.
        #[arg(long)]
        cli: bool,

        /// Pull a specific image tag instead of the configured one.
        #[arg(long, value_name = "TAG")]
        image: Option<String>,

        /// Apply without the questions.
        #[arg(long)]
        yes: bool,

        /// Print what the upgrade would change and change nothing.
        #[command(flatten)]
        dry_run: DryRun,

        /// Refuse the questions of the upgrade.
        #[command(flatten)]
        no_input: NoInput
    },

    /// Show the server log, live while the server runs.
    ///
    /// When the server does not run, the last written log file shows. While
    /// the log follows, Ctrl-C stops the view — the server keeps running.
    Log {
        /// Filter the noise and color the lines by meaning.
        #[arg(long)]
        pretty: bool
    },

    /// Write the status and log files the Mandara widget reads.
    ///
    /// The files land in the state directory under `xenon/widget`. The
    /// timer keeps them fresh while the server runs.
    Widget {
        /// Install the timer that refreshes the files every 10 seconds.
        #[arg(long)]
        timer: bool,

        /// Remove the timer that refreshes the files.
        #[arg(long)]
        no_timer: bool
    },

    /// Print the shell completion, or install it.
    ///
    /// The install action writes the completion where the shell reads it;
    /// the other actions print the script to the terminal.
    #[command(subcommand)]
    Completions(CompletionsAction),

    /// Talk to the server with your voice.
    ///
    /// The microphone in, the speaker out, the Flash model between. The
    /// recording and the speech run on the NPU models.
    #[command(name = "voice")]
    Voice {
        /// The voice action; without it, the talk loop runs.
        #[command(subcommand)]
        action: Option<VoiceCommand>
    },

    /// Serve this machine's models over the Model Context Protocol.
    ///
    /// An agent on this machine calls every specialized model by task:
    /// images, speech in and out, embeddings, rerank, decisions, moderation.
    #[command(name = "mcp")]
    Mcp,

    /// Learn the server's official documentation.
    ///
    /// The author's agent map lists every page, and the pages land in a
    /// local knowledge base the `docs` MCP tool reads offline.
    Learn {
        /// Re-fetch every page even when the base is fresh.
        #[arg(long)]
        force: bool
    },

    /// Show and change the settings.
    #[command(subcommand)]
    Config(ConfigCmd),

    /// Manage the integrations with the surrounding tools.
    #[command(subcommand)]
    Integrations(IntegrationsCmd),

    /// Find the command a word means.
    ///
    /// The search reads the names, the aliases, and the purposes of every
    /// command and answers with the path and the one line beside it. A
    /// misspelling still answers, through the near miss the errors suggest.
    /// `xenon search` is the web search service; this finds a command.
    Find {
        /// The word to look for: part of a name, an alias, or a purpose.
        word: String,

        /// Print one JSON document instead of the report.
        #[command(flatten)]
        json: JsonOut
    },

    /// Print the command tree as one JSON document.
    ///
    /// Every command and subcommand with its arguments, their types and their
    /// defaults, its aliases, its group, and whether it deletes files or stops
    /// something that runs. Name a command to get that one command alone.
    Schema {
        /// The command to describe, by path: `model list`.
        command: Vec<String>
    },

    /// Run the Claude Code prompt hook.
    #[command(hide = true)]
    Hook {
        /// The hook that runs.
        #[arg(value_enum, default_value = "claude")]
        kind: HookKind
    },

    /// Repository development tools.
    #[command(subcommand)]
    Dev(DevCmd)
}

/// The supported hook kinds.
#[derive(Debug, Clone, ValueEnum)]
pub enum HookKind {
    /// The Claude Code `UserPromptSubmit` hook.
    Claude
}

/// The voice commands; without one, the talk loop runs.
#[derive(Debug, Clone, Subcommand)]
pub enum VoiceCommand {
    /// Record, transcribe, chat, and speak the reply, until Ctrl-C or a
    /// stop word.
    Talk,
    /// Stay on: the wake word starts every turn; «стоп» ends it.
    Daemon,
    /// Speak one text on the speaker.
    Say {
        /// The text to speak.
        text:  String,
        /// The preset voice: `aiden`, `dylan`, `eric`, `ono_anna`, `ryan`,
        /// `serena`, `sohee`, `uncle_fu`, `vivian`.
        #[arg(long, default_value = "serena")]
        voice: String
    },
    /// Record, transcribe, and print what it hears.
    Hear
}

/// The preset commands.
///
/// A preset is a TOML file in the machine's presets directory; the files
/// are written by hand and read by every command here.
#[derive(Debug, Clone, Subcommand)]
pub enum PresetCmd {
    /// List the presets and name the active one.
    List {
        /// Print one JSON document instead of the report.
        #[command(flatten)]
        json: JsonOut,

        /// Cut the items to the first N rows; the total still reports the whole
        /// list.
        #[command(flatten)]
        limit: LimitArgs
    },
    /// Show one preset's settings.
    Show {
        /// The preset to show.
        name: String
    },
    /// Check a preset against this machine without starting anything.
    Check {
        /// The preset to check.
        name: String
    },
    /// Point the next start at a preset.
    Use {
        /// The preset to apply.
        name: String
    },
    /// Clear the active preset.
    ///
    /// The next start uses the settings file alone.
    Unset
}

/// The settings commands.
#[derive(Debug, Clone, Subcommand)]
pub enum ConfigCmd {
    /// List the settings with their values and the file they live in.
    List {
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
    /// Show one setting.
    Get {
        /// The setting key, for example PORT.
        key: String,

        /// Print one JSON document instead of the report.
        #[command(flatten)]
        json: JsonOut
    },
    /// Report the context the next start runs with, or write a new one.
    ///
    /// A number writes `HALOGEN_CTX` and reports what the next start runs with.
    /// No number reports alone.
    Context {
        /// The context to write, in tokens, for example 1048576.
        positions: Option<u64>,

        /// Print one JSON document instead of the report.
        #[command(flatten)]
        json: JsonOut
    },
    /// Set one setting.
    Set {
        /// The setting key, for example PORT.
        key:   String,
        /// The value to write.
        value: String
    },
    /// Generate a new API key, write it everywhere, and restart the server.
    RotateKey,
    /// Show the file the settings live in.
    Path
}

impl Cli {
    /// The command to run, with the status as the default.
    #[must_use]
    pub fn effective_command(&self) -> Commands {
        self.command
            .clone()
            .unwrap_or_else(|| Commands::Status(StatusArgs::default()))
    }

    /// Whether this invocation is a detached model runner.
    ///
    /// The detached child writes to a log file and is watched by the command
    /// that spawned it, so its failures are reported there, not beside the
    /// log.
    #[must_use]
    pub const fn runs_detached(&self) -> bool {
        matches!(
            self.command,
            Some(Commands::Model(ModelsCmd::Use {
                detach: true,
                ..
            }))
        )
    }

    /// Whether the invocation carries `--no-input`.
    ///
    /// The flag belongs to the commands that ask, so the answer is read from
    /// the command that was chosen. A command that never asks carries no flag
    /// and answers false, and a run without a terminal refuses its questions
    /// on its own.
    #[must_use]
    pub const fn refuses_questions(&self) -> bool {
        let Some(command) = &self.command else {
            return false;
        };
        match command {
            Commands::Init {
                no_input, ..
            }
            | Commands::Upgrade {
                no_input, ..
            }
            | Commands::Model(
                ModelsCmd::Install {
                    no_input, ..
                }
                | ModelsCmd::Remove {
                    no_input, ..
                }
            ) => no_input.no_input,
            _ => false
        }
    }
}

#[cfg(test)]
mod hint_command_tests {
    use std::{
        fs::{read_dir, read_to_string},
        path::{Path, PathBuf}
    };

    use clap::CommandFactory;

    use super::Cli;

    /// Every `.rs` file under `src`.
    fn sources(dir: &Path, files: &mut Vec<PathBuf>) {
        let Ok(entries) = read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, files);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }

    /// The subcommand path a backticked hint names, stops at flags or values.
    fn command_words(literal: &str) -> Vec<&str> {
        literal
            .split_whitespace()
            .skip(1)
            .take_while(|word| {
                word.chars().next().is_some_and(|first| {
                    first.is_ascii_lowercase()
                        && word
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c == '-' || c.is_ascii_digit())
                })
            })
            .collect()
    }

    #[test]
    fn every_hinted_command_exists_in_the_cli() {
        let root = Cli::command();
        let mut files = Vec::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files
        );
        let mut lies = Vec::new();
        for file in files {
            let Ok(content) = read_to_string(&file) else {
                continue;
            };
            let mut rest = content.as_str();
            while let Some(start) = rest.find("`xenon ") {
                rest = &rest[start + 1..];
                let Some(end) = rest.find('`') else {
                    break;
                };
                let literal = &rest[..end];
                let mut command = &root;
                for word in command_words(literal) {
                    if command.get_subcommands().next().is_none() {
                        break;
                    }
                    let matches = |sub: &clap::Command| {
                        sub.get_name() == word || sub.get_all_aliases().any(|alias| alias == word)
                    };
                    if let Some(sub) = command.get_subcommands().find(|sub| matches(sub)) {
                        command = sub;
                    } else {
                        lies.push(format!(
                            "{}: `{literal}` has no `{word}` subcommand",
                            file.display()
                        ));
                        break;
                    }
                }
            }
        }
        assert!(
            lies.is_empty(),
            "hints name commands that do not exist:\n{}",
            lies.join("\n")
        );
    }
}
