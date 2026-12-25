// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The two marks the schema carries and clap holds no room for: the group a
//! command sits under, and whether the command deletes files or stops
//! something that runs.
//!
//! The group is read from the table the root help prints, so the help and the
//! schema can never disagree about where a command sits. Destructiveness has
//! no source in clap, so the list lives here and a test holds it to the
//! commands that exist.

use crate::cli::help;

/// The commands that delete files, or stop something that is running.
///
/// A command joins this list when running it takes something away — the model
/// files, the running server, the search service — instead of adding to the
/// machine. Reading a report never belongs here.
const DESTRUCTIVE: &[&str] = &[
    "stop",
    "search stop",
    "model remove",
    "model use",
    "upgrade",
    "config rotate-key"
];

/// Whether the command at this path deletes files or stops something running.
///
/// # Arguments
///
/// * `path` — the command names under the binary, for example `model remove`.
pub(super) fn destructive(path: &str) -> bool {
    DESTRUCTIVE.contains(&path)
}

/// The group a command sits under.
///
/// A root command takes the heading the help prints it under; every command
/// below it belongs to the group of its parent, because a subcommand has no
/// heading of its own.
///
/// # Arguments
///
/// * `parent` — the path of the parent command, empty at the root.
/// * `name` — the name of the command.
/// * `inherited` — the group the parent carries.
pub(super) fn group(
    parent: &str,
    name: &str,
    inherited: Option<&'static str>
) -> Option<&'static str> {
    if parent.is_empty() {
        help::group_of(name)
    } else {
        inherited
    }
}

#[cfg(test)]
mod tests {
    use clap::{Command, CommandFactory};

    use super::DESTRUCTIVE;
    use crate::cli::args::Cli;

    /// Every path the command tree holds, aliases left out.
    fn paths(command: &Command, parent: &str, found: &mut Vec<String>) {
        for sub in command.get_subcommands() {
            let path = if parent.is_empty() {
                sub.get_name().to_string()
            } else {
                format!("{parent} {}", sub.get_name())
            };
            found.push(path.clone());
            paths(sub, &path, found);
        }
    }

    #[test]
    fn the_destructive_list_names_commands_that_exist() {
        let mut command = Cli::command();
        command.build();
        let mut found = Vec::new();
        paths(&command, "", &mut found);
        let unknown: Vec<&&str> = DESTRUCTIVE
            .iter()
            .filter(|path| !found.iter().any(|held| held == *path))
            .collect();
        assert!(
            unknown.is_empty(),
            "the list names commands that do not exist: {unknown:?}"
        );
    }

    #[test]
    fn a_command_that_reads_a_report_is_never_destructive() {
        assert!(!super::destructive("status"));
        assert!(!super::destructive("model list"));
        assert!(!super::destructive("doctor"));
        assert!(super::destructive("model remove"));
        assert!(super::destructive("stop"));
    }
}
