// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The root help, with the commands printed under their groups.
//!
//! clap prints every subcommand under one heading and holds no heading of its
//! own per subcommand. The template installed here splits the same list into
//! groups, so the root help reads by what a command is for instead of as one
//! flat wall.

use std::{
    env::var,
    io::{IsTerminal, stdout}
};

use clap::Command;

use super::args::CLI_STYLES;

/// The groups the root help prints the commands under, in reading order.
const GROUPS: &[(&str, &[&str])] = &[
    (
        "Server",
        &["status", "start", "stop", "model", "search", "log"]
    ),
    (
        "Setup",
        &["init", "config", "preset", "integrations", "completions"]
    ),
    (
        "Maintenance",
        &[
            "doctor", "system", "version", "update", "upgrade", "learn", "widget"
        ]
    ),
    ("Discover", &["find", "schema"]),
    ("Agents", &["mcp", "voice", "dev"])
];

/// The commands the root help lists outside every group.
const UNGROUPED: &[&str] = &["help"];

/// The group a root command sits under, when the help groups it.
///
/// The schema reads the table through this instead of holding a list of its
/// own, so the two can never disagree about where a command sits.
///
/// # Arguments
///
/// * `name` — the name of the root command.
#[must_use]
pub fn group_of(name: &str) -> Option<&'static str> {
    GROUPS
        .iter()
        .find(|&&(_, names)| names.contains(&name))
        .map(|&(heading, _)| heading)
}

/// Every group the root help prints, in reading order.
///
/// # Returns
///
/// The headings, in the order the help lists them.
#[must_use]
pub fn groups() -> Vec<&'static str> {
    GROUPS.iter().map(|&(heading, _)| heading).collect()
}

/// One command of the grouped list: its name and the line it prints.
type Entry = (String, String);

/// Install the grouped help template on the root command.
///
/// # Arguments
///
/// * `command` — the root command the template is built for.
#[must_use]
pub fn grouped(command: Command) -> Command {
    let mut command = command;
    command.build();
    let template = template(&command);
    command.help_template(template)
}

/// The help template of the root command.
///
/// The about, the usage line, and the options keep the template tags, so clap
/// renders them with its own colors and wrapping. The command list is written
/// here, because clap has no grouping of its own to render.
fn template(command: &Command) -> String {
    let (header, header_end, literal, literal_end) = palette();
    let entries = entries(command);
    let width = width(&entries);
    let mut parts = Vec::with_capacity(GROUPS.len() + UNGROUPED.len() + 2);
    parts.push(String::from(
        "{before-help}{about-with-newline}\n{usage-heading} {usage}\n\n"
    ));
    for &(heading, names) in GROUPS {
        parts.push(format!("{header}{heading}:{header_end}\n"));
        parts.extend(
            names
                .iter()
                .map(|name| line(&entries, name, &literal, &literal_end, width))
        );
        parts.push(String::from("\n"));
    }
    parts.extend(
        UNGROUPED
            .iter()
            .map(|name| line(&entries, name, &literal, &literal_end, width))
    );
    parts.push(format!("\n{header}Options:{header_end}\n"));
    parts.push(String::from("{options}{after-help}"));
    parts.concat()
}

/// The colors the grouped list writes its headings and names with.
///
/// A terminal without color gets empty strings, so the list stays plain the
/// same way the rest of the help does.
fn palette() -> (String, String, String, String) {
    if !colored() {
        return (String::new(), String::new(), String::new(), String::new());
    }
    (
        CLI_STYLES.get_header().to_string(),
        format!("{:#}", CLI_STYLES.get_header()),
        CLI_STYLES.get_literal().to_string(),
        format!("{:#}", CLI_STYLES.get_literal())
    )
}

/// Whether this terminal takes the colors of the help.
fn colored() -> bool {
    stdout().is_terminal() && var("NO_COLOR").is_err()
}

/// The visible commands of the root command, with the line each prints.
fn entries(command: &Command) -> Vec<Entry> {
    command
        .get_subcommands()
        .filter(|sub| !sub.is_hide_set())
        .map(|sub| {
            let about = sub
                .get_about()
                .or_else(|| sub.get_long_about())
                .map_or_else(String::new, ToString::to_string);
            (sub.get_name().to_string(), about)
        })
        .collect()
}

/// The width of the name column of the grouped list.
fn width(entries: &[Entry]) -> usize {
    entries
        .iter()
        .map(|(name, _)| name.chars().count())
        .max()
        .unwrap_or(2)
}

/// The line one command prints in the grouped list.
///
/// # Arguments
///
/// * `entries` — every command of the root help, with the line it prints.
/// * `name` — the command the line is for.
/// * `literal` — the color a command name opens with.
/// * `literal_end` — the color a command name closes with.
/// * `width` — the width of the name column.
fn line(entries: &[Entry], name: &str, literal: &str, literal_end: &str, width: usize) -> String {
    let Some((_, about)) = entries.iter().find(|(entry, _)| entry == name) else {
        return String::new();
    };
    let padding = " ".repeat(width + 2 - name.chars().count());
    format!("  {literal}{name}{literal_end}{padding}{about}\n")
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::{GROUPS, UNGROUPED, template};
    use crate::cli::args::Cli;

    /// The longest description the grouped list holds on one line.
    const MAX_ABOUT: usize = 64;

    /// The visible commands of the root help, by name.
    fn visible() -> Vec<String> {
        let mut command = Cli::command();
        command.build();
        command
            .get_subcommands()
            .filter(|sub| !sub.is_hide_set())
            .map(|sub| sub.get_name().to_string())
            .collect()
    }

    /// Every name the groups and the ungrouped list hold.
    fn listed() -> Vec<&'static str> {
        GROUPS
            .iter()
            .flat_map(|&(_, names)| names.iter().copied())
            .chain(UNGROUPED.iter().copied())
            .collect()
    }

    #[test]
    fn every_command_sits_in_exactly_one_place() {
        let visible = visible();
        let listed = listed();
        let unlisted: Vec<&String> = visible
            .iter()
            .filter(|name| !listed.contains(&name.as_str()))
            .collect();
        assert!(
            unlisted.is_empty(),
            "the root help drops these commands: {unlisted:?}"
        );
        let unknown: Vec<&&str> = listed
            .iter()
            .filter(|name| !visible.iter().any(|shown| shown == *name))
            .collect();
        assert!(
            unknown.is_empty(),
            "the groups name commands that do not exist: {unknown:?}"
        );
        let duplicates = listed.len()
            != listed
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len();
        assert!(!duplicates, "the groups list a command twice");
    }

    #[test]
    fn every_description_fits_the_column() {
        let mut command = Cli::command();
        command.build();
        let too_long: Vec<String> = command
            .get_subcommands()
            .filter(|sub| !sub.is_hide_set())
            .filter_map(|sub| {
                let about = sub
                    .get_about()
                    .map_or_else(String::new, ToString::to_string);
                (about.chars().count() > MAX_ABOUT).then(|| format!("{}: {about}", sub.get_name()))
            })
            .collect();
        assert!(
            too_long.is_empty(),
            "these descriptions wrap the grouped list: {too_long:?}"
        );
    }

    #[test]
    fn the_template_keeps_the_parts_clap_renders() {
        let mut command = Cli::command();
        command.build();
        let template = template(&command);
        assert!(template.contains("{usage-heading}"), "{template}");
        assert!(template.contains("{options}"), "{template}");
        for &(heading, _) in GROUPS {
            assert!(template.contains(heading), "{template}");
        }
    }
}
