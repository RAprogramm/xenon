// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! CLI argument definitions — ergonomic, unified structure.

use std::{env::var, fs::read_to_string, process::id};
pub mod models;
pub mod server;
pub mod tools;

use clap::{
    Parser, Subcommand, ValueEnum,
    builder::styling::{AnsiColor, Effects, Styles}
};
pub use models::{GroupBy, ModelFilter, ModelsCmd, SortBy};
pub use server::{AutostartAction, EngineArgs, NpuCommand, StatusArgs};
pub use tools::{DevCmd, HooksAction, IntegrationsCmd, OpencodeAction, SearchCommand};

#[derive(Parser, Debug)]
#[command(
    name = "xenon",
    styles = CLI_STYLES,
    version,
    about = "Xenon — manage Qwen3.8-Flash-Next server and models on AMD Strix Halo",
    long_about = "Complete management for Halogen Flash and its models.\n\nValidated on AMD Ryzen AI Max+ 395 (128 GB) with Radeon 8060S GPU + Ryzen AI NPU.\n\nDefault command (no args) shows server status."
)]
pub struct Cli {
    /// The command to run. Without it, the status is shown.
    #[command(subcommand)]
    pub command: Option<Commands>
}

/// The palette of the help and the errors: cargo-grade, brand green.
const CLI_STYLES: Styles = Styles::styled()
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
    /// Show the status: the CLI itself, the machine, the server, and the
    /// models the server serves, each with the state it is in and the
    /// memory it takes.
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

    /// Manage the models: list, install, remove, switch, and the NPU models.
    ///
    /// The NPU models carry the small jobs: image generation, embeddings,
    /// and speech. They live under `xenon model npu`.
    #[command(subcommand, name = "model", alias = "models")]
    Model(ModelsCmd),

    /// Manage the web search service.
    #[command(subcommand)]
    Search(SearchCommand),

    /// Show what this machine is and whether it can run Halogen Flash.
    System,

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
        yes: bool
    },

    /// Work with the named presets: a model, its memory shape, and the NPU
    /// set that applies on the next start.
    /// Show the versions and the last update dates.
    Version,

    /// Run the host checks a start depends on: kernel, KFD SVM, firmware,
    /// memory carve-out, GTT, memlock, IOMMU, NPU, the client alias.
    Doctor,

    /// Work with the named presets: a model, its memory shape, and the NPU
    /// set that applies on the next start.
    #[command(subcommand, name = "preset")]
    Preset(PresetCmd),

    /// Check the CLI itself, Halogen Flash, the models, and the NPU models
    /// for updates.
    ///
    /// The command refreshes the upstream registry cache and reports what is
    /// new. Nothing is downloaded or replaced.
    Update,

    /// Apply the updates the update command found.
    ///
    /// Without a scope flag every part comes up to date, the CLI binary
    /// included.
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

        /// Print the upgrade plan without executing it.
        #[arg(long)]
        plan: bool
    },

    /// Show the server log: followed live while the server runs, the last
    /// written file when it does not.
    ///
    /// While it follows, Ctrl-C stops — the server keeps running.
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

    /// Print the shell completion, or install it where the shell reads it.
    #[command(subcommand)]
    Completions(CompletionsAction),

    /// Talk to the server with your voice: the microphone in, the speaker
    /// out, the Flash model between. The recording and the speech run on
    /// the NPU models.
    #[command(name = "voice")]
    Voice {
        /// The voice action; without it, the talk loop runs.
        #[command(subcommand)]
        action: Option<VoiceCommand>
    },

    /// Serve the models of this machine over the Model Context Protocol, so
    /// an agent on this machine calls every specialized model by task:
    /// images, speech in and out, embeddings, rerank, decisions, moderation.
    #[command(name = "mcp")]
    Mcp,

    /// Learn the server's official documentation: the author's agent map
    /// lists every page, and the pages land in a local knowledge base the
    /// `docs` MCP tool reads offline.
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

/// The shells the completion registration exists for.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ShellKind {
    /// The Bourne-Again shell.
    Bash,
    /// The Elvish shell.
    Elvish,
    /// The friendly interactive shell.
    Fish,
    /// The Nushell.
    #[value(name = "nu", alias = "nushell")]
    Nushell,
    /// PowerShell.
    Powershell,
    /// The Z shell.
    Zsh
}

impl ShellKind {
    /// Every shell the completion exists for.
    pub const ALL: [Self; 6] = [
        Self::Bash,
        Self::Elvish,
        Self::Fish,
        Self::Nushell,
        Self::Powershell,
        Self::Zsh
    ];

    /// The name the completion module knows the shell by.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Elvish => "elvish",
            Self::Fish => "fish",
            Self::Nushell => "nu",
            Self::Powershell => "powershell",
            Self::Zsh => "zsh"
        }
    }

    /// The shell a `$SHELL` basename names, when this program knows it.
    #[must_use]
    pub fn from_env_name(name: &str) -> Option<Self> {
        match name {
            "bash" => Some(Self::Bash),
            "elvish" => Some(Self::Elvish),
            "fish" => Some(Self::Fish),
            "nu" | "nushell" => Some(Self::Nushell),
            "pwsh" | "powershell" => Some(Self::Powershell),
            "zsh" => Some(Self::Zsh),
            _ => None
        }
    }

    /// The shell this program runs in, when it can be detected.
    ///
    /// The process tree wins: the shell that started this program is the
    /// shell the detection names. `$SHELL` is the fallback when the tree
    /// holds no shell.
    #[must_use]
    pub fn detect() -> Option<Self> {
        ancestor_shell().or_else(|| {
            var("SHELL").ok().and_then(|shell| {
                Self::from_env_name(shell.rsplit('/').next().unwrap_or_default())
            })
        })
    }
}

/// The shell named by the closest ancestor process that is a shell.
fn ancestor_shell() -> Option<ShellKind> {
    let mut pid = id();
    for _ in 0..16 {
        let status = read_to_string(format!("/proc/{pid}/status")).ok()?;
        let parent: u32 = status
            .lines()
            .find_map(|line| line.strip_prefix("PPid:"))?
            .trim()
            .parse()
            .ok()?;
        if parent <= 1 {
            return None;
        }
        let comm = read_to_string(format!("/proc/{parent}/comm"))
            .ok()?
            .trim()
            .to_string();
        if let Some(kind) = ShellKind::from_env_name(&comm) {
            return Some(kind);
        }
        pid = parent;
    }
    None
}

/// What the completions command does.
#[derive(Debug, Clone, Subcommand)]
pub enum CompletionsAction {
    /// Print the bash registration script.
    Bash,
    /// Print the elvish registration script.
    Elvish,
    /// Print the fish registration script.
    Fish,
    /// Print the nushell completion module.
    #[command(alias = "nu")]
    Nushell,
    /// Print the powershell registration script.
    Powershell,
    /// Print the zsh registration script.
    Zsh,
    /// Write the completion where the shell reads it.
    Install {
        /// The shell the completion is installed for. Detected from the
        /// running shell when missing.
        #[arg(value_enum)]
        shell: Option<ShellKind>
    }
}

impl CompletionsAction {
    /// The shell the action prints the script for.
    ///
    /// The install action writes a file instead and carries its own shell.
    #[must_use]
    pub const fn shell_kind(&self) -> Option<ShellKind> {
        match self {
            Self::Bash => Some(ShellKind::Bash),
            Self::Elvish => Some(ShellKind::Elvish),
            Self::Fish => Some(ShellKind::Fish),
            Self::Nushell => Some(ShellKind::Nushell),
            Self::Powershell => Some(ShellKind::Powershell),
            Self::Zsh => Some(ShellKind::Zsh),
            Self::Install {
                ..
            } => None
        }
    }

    /// The shell name the action prints the script for.
    #[must_use]
    pub const fn shell(&self) -> Option<&'static str> {
        match Self::shell_kind(self) {
            Some(kind) => Some(kind.as_str()),
            None => None
        }
    }
}

/// The preset commands.
///
/// A preset is a TOML file in the machine's presets directory; the files
/// are written by hand and read by every command here.
#[derive(Debug, Clone, Subcommand)]
pub enum PresetCmd {
    /// List the presets and name the active one.
    List,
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
    /// Clear the active preset; the next start uses the settings file.
    Unset
}

/// The settings commands.
#[derive(Debug, Clone, Subcommand)]
pub enum ConfigCmd {
    /// List the settings with their values and the file they live in.
    List,
    /// Show one setting.
    Get {
        /// The setting key, for example PORT.
        key: String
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
