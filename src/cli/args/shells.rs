// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The shells the completion registration exists for, and the completions
//! command that registers them.

use std::{env::var, fs::read_to_string, process::id};

use clap::{Subcommand, ValueEnum};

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
