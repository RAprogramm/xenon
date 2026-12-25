// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The plugin command descriptions, derived from the CLI definition.
//!
//! The CLI definition is the single source of the descriptions: clap builds
//! the help from it and the sync writes the same text into the plugin command
//! files, so no hand-written copy can drift. The check mode reports the drift
//! instead of writing it, and the repository gates run it.

use std::{
    fs::{read_to_string, write},
    iter::once
};

use clap::{Command as ClapCommand, CommandFactory};

use crate::{
    cli::{
        args::Cli,
        output::{ok, warn}
    },
    dev::{readme, repo_root},
    error::{AppError, AppResult}
};

/// One plugin command file and the CLI command its description comes from.
///
/// The fixed description names the plugin commands that are not one CLI
/// command: the installed list narrows the model list, and the help describes
/// the whole surface instead of a single command.
struct Source {
    /// The file stem in the plugin command folder.
    file:  &'static str,
    /// The path of the CLI command the description comes from.
    path:  &'static [&'static str],
    /// The description the plugin command keeps instead of the CLI one.
    fixed: Option<&'static str>
}

/// Every plugin command file and where its description comes from.
const SOURCES: &[Source] = &[
    Source {
        file:  "status",
        path:  &["status"],
        fixed: None
    },
    Source {
        file:  "start",
        path:  &["start"],
        fixed: None
    },
    Source {
        file:  "stop",
        path:  &["stop"],
        fixed: None
    },
    Source {
        file:  "npu",
        path:  &["model", "npu"],
        fixed: None
    },
    Source {
        file:  "models",
        path:  &["model", "list"],
        fixed: None
    },
    Source {
        file:  "installed",
        path:  &["model", "list"],
        fixed: Some("List installed main and NPU models")
    },
    Source {
        file:  "install",
        path:  &["model", "install"],
        fixed: None
    },
    Source {
        file:  "delete",
        path:  &["model", "remove"],
        fixed: None
    },
    Source {
        file:  "use",
        path:  &["model", "use"],
        fixed: None
    },
    Source {
        file:  "restart",
        path:  &["model", "restart"],
        fixed: None
    },
    Source {
        file:  "serve",
        path:  &["model", "npu", "serve"],
        fixed: None
    },
    Source {
        file:  "init",
        path:  &["init"],
        fixed: None
    },
    Source {
        file:  "find",
        path:  &["find"],
        fixed: None
    },
    Source {
        file:  "schema",
        path:  &["schema"],
        fixed: None
    },
    Source {
        file:  "help",
        path:  &[],
        fixed: Some("List all Xenon commands with one line each")
    }
];

/// The description of the CLI command at a path of names.
fn about_at(command: &ClapCommand, path: &[&str]) -> Option<String> {
    let Some((head, tail)) = path.split_first() else {
        return command
            .get_about()
            .or_else(|| command.get_long_about())
            .map(ToString::to_string);
    };
    about_at(
        command
            .get_subcommands()
            .find(|sub| sub.get_name() == *head)?,
        tail
    )
}

/// The description one plugin command file should hold.
///
/// # Arguments
///
/// * `command` — the built CLI command the description comes from.
/// * `source` — the plugin command file and where its text comes from.
///
/// # Errors
///
/// Returns an error when the CLI definition names no command the source
/// expects.
fn wanted_description(command: &ClapCommand, source: &Source) -> AppResult<String> {
    if let Some(fixed) = source.fixed {
        return Ok(fixed.to_string());
    }
    about_at(command, source.path).ok_or_else(|| AppError::Generic {
        message: format!("the CLI names no command at {}", source.path.join(" "))
    })
}

/// Replace the description field of the front matter of one file.
///
/// # Errors
///
/// Returns an error when the file holds no description field.
fn set_description(content: &str, description: &str) -> AppResult<String> {
    let mut lines = content.lines().map(str::to_string).collect::<Vec<_>>();
    let mut in_front_matter = false;
    let mut found = false;
    for line in &mut lines {
        if line.trim() == "---" {
            in_front_matter = !in_front_matter;
            continue;
        }
        if in_front_matter && line.trim_start().starts_with("description:") {
            *line = format!("description: {description}");
            found = true;
        }
    }
    if !found {
        return Err(AppError::Generic {
            message: "the plugin command file holds no description".to_string()
        });
    }
    Ok(lines.join("\n") + if content.ends_with('\n') { "\n" } else { "" })
}

/// Report the CLI commands that hold no plugin command file.
fn report_uncovered(command: &ClapCommand) {
    let covered = SOURCES
        .iter()
        .filter_map(|source| source.path.first().copied())
        .chain(once("help"))
        .collect::<Vec<_>>();
    let missing = command
        .get_subcommands()
        .filter(|sub| !sub.is_hide_set() && !covered.iter().any(|name| *name == sub.get_name()))
        .map(|sub| sub.get_name().to_string())
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        warn(&format!(
            "No plugin command file yet: {}. Add one and run `xenon dev sync`.",
            missing.join(", ")
        ));
    }
}

/// Run the sync.
///
/// # Arguments
///
/// * `check` — report the drift instead of writing it.
///
/// # Returns
///
/// `Ok(true)` when the descriptions match and nothing was written.
///
/// # Errors
///
/// Returns an error when a command file cannot be read or the CLI definition
/// names no command the sync expects.
pub fn run(check: bool) -> AppResult<bool> {
    let root = repo_root();
    let command = Cli::command();
    let mut drifted = Vec::new();
    let mut updated = 0;
    for source in SOURCES {
        let wanted = wanted_description(&command, source)?;
        let path = root
            .join(".claude-plugin/commands")
            .join(format!("{}.md", source.file));
        if !path.exists() {
            drifted.push(format!(
                "{}: the plugin command file is missing",
                source.file
            ));
            continue;
        }
        let current = readme::read_command(&path)?.description;
        if current == wanted {
            continue;
        }
        drifted.push(format!("{file}: {current} -> {wanted}", file = source.file));
        if !check {
            let content = read_to_string(&path)?;
            write(&path, set_description(&content, &wanted)?)?;
            updated += 1;
        }
    }
    report_uncovered(&command);
    if check {
        if drifted.is_empty() {
            ok("The plugin command descriptions match the CLI.");
            return Ok(true);
        }
        for line in &drifted {
            warn(line);
        }
        return Ok(false);
    }
    if updated > 0 {
        ok(&format!(
            "Updated {updated} plugin command descriptions. Run `xenon dev readme` for the table."
        ));
    } else {
        ok("The plugin command descriptions match the CLI.");
    }
    Ok(true)
}
