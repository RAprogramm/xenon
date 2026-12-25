// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The machine-readable description of the command tree: `xenon schema`.
//!
//! The document is built from the clap definition the help is built from, so
//! it cannot drift from the commands the binary runs. The names, the
//! arguments, the types, the defaults, the aliases, and the group every
//! command sits under all come out of [`Cli::command`]. The `marks` module
//! adds the one fact clap holds no room for — which commands delete files, or
//! stop something that runs.

mod marks;
mod node;

use clap::{Command, CommandFactory, builder::StyledStr};
use serde_json::{Value, json};

use crate::{
    cli::{args::Cli, help, report::SCHEMA_VERSION},
    error::{AppError, AppResult}
};

/// The command clap adds to every tree to print the help of the others.
const HELP: &str = "help";

/// One command of the tree, as the search reads it.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The path of the command under the binary: `model list`.
    pub path:        String,
    /// The name of the command on its own.
    pub name:        String,
    /// The one line the help prints beside the command.
    pub about:       String,
    /// The alternative names the command answers to.
    pub aliases:     Vec<String>,
    /// The group the root help lists the command under.
    pub group:       Option<&'static str>,
    /// Whether the command deletes files, or stops something that runs.
    pub destructive: bool
}

/// Every command of the tree, the root commands first.
///
/// # Returns
///
/// One entry per command and subcommand, in the order the tree holds them.
#[must_use]
pub fn entries() -> Vec<Entry> {
    let root = built();
    let mut found = Vec::new();
    collect(&root, "", None, &mut found);
    found
}

/// The whole command tree as one document.
///
/// # Returns
///
/// The document `xenon schema` prints.
#[must_use]
pub fn document() -> Value {
    let root = built();
    json!({
        "schema_version": SCHEMA_VERSION,
        "name": root.get_name(),
        "about": text(root.get_about()),
        "version": root.get_version(),
        "groups": help::groups(),
        "commands": node::children(&root, root.get_name(), "", None)
    })
}

/// One command's slice of the tree.
///
/// # Arguments
///
/// * `path` — the command names under the binary, for example `["model",
///   "list"]`.
///
/// # Returns
///
/// The node of the command the path names, in the shape a tree node takes.
///
/// # Errors
///
/// Returns [`AppError::CommandNotFound`] when no command sits at the path.
pub fn command(path: &[&str]) -> AppResult<Value> {
    let root = built();
    let mut current = &root;
    let mut relative = String::new();
    let mut group = None;
    let mut walked = Vec::new();
    for name in path {
        walked.push(*name);
        let Some(next) = subcommands(current)
            .into_iter()
            .find(|sub| answers(sub, name))
        else {
            return Err(AppError::CommandNotFound {
                command: walked.join(" ")
            });
        };
        group = marks::group(&relative, next.get_name(), group);
        relative = join(&relative, next.get_name());
        current = next;
    }
    Ok(node::of(current, root.get_name(), &relative, group))
}

/// The command tree, built the way the help builds it.
fn built() -> Command {
    let mut command = Cli::command();
    command.build();
    command
}

/// The subcommands a command answers with.
///
/// clap fills its own `help` command with one child per command whose help it
/// prints. Those children repeat the tree the document already carries and
/// take no argument of their own, so they stay out of the schema and out of
/// the search; the `help` command itself stays.
fn subcommands(command: &Command) -> Vec<&Command> {
    if command.get_name() == HELP {
        return Vec::new();
    }
    command.get_subcommands().collect()
}

/// Gather every command of the tree, each root command before its own.
fn collect(
    command: &Command,
    relative: &str,
    group: Option<&'static str>,
    found: &mut Vec<Entry>
) {
    for sub in subcommands(command) {
        let path = join(relative, sub.get_name());
        let own = marks::group(relative, sub.get_name(), group);
        found.push(Entry {
            path:        path.clone(),
            name:        sub.get_name().to_string(),
            about:       text(sub.get_about()),
            aliases:     node::aliases(sub),
            group:       own,
            destructive: marks::destructive(&path)
        });
        collect(sub, &path, own, found);
    }
}

/// Whether a subcommand answers to the name the caller wrote.
fn answers(sub: &Command, name: &str) -> bool {
    sub.get_name() == name || sub.get_all_aliases().any(|alias| alias == name)
}

/// The path of a command under the binary, with the names joined by spaces.
fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent} {name}")
    }
}

/// The description of a command or an argument, empty when it has none.
pub(super) fn text(value: Option<&StyledStr>) -> String {
    value.map_or_else(String::new, ToString::to_string)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{document, entries};

    #[test]
    fn the_tree_carries_every_command_the_help_lists() {
        let paths: Vec<String> = entries().into_iter().map(|entry| entry.path).collect();
        assert!(paths.contains(&String::from("status")));
        assert!(paths.contains(&String::from("model list")));
        assert!(paths.contains(&String::from("model npu host-install")));
        assert!(paths.contains(&String::from("find")));
        assert!(paths.contains(&String::from("schema")));
    }

    #[test]
    fn the_document_names_the_groups_the_help_prints() {
        let document = document();
        let groups = document["groups"].as_array().expect("the groups");
        assert!(groups.iter().any(|group| group == "Server"));
        assert!(groups.iter().any(|group| group == "Discover"));
    }

    #[test]
    fn an_unknown_command_name_fails_with_the_name_typed() {
        let error = super::command(&["model", "bogus"]).expect_err("no such command");
        assert_eq!(error.to_string(), "unknown command: model bogus");
    }

    #[test]
    fn a_command_answers_by_its_alias_and_carries_its_group() {
        let node = super::command(&["models", "rm"]).expect("the alias resolves");
        assert_eq!(node["path"], json!("xenon model remove"));
        assert_eq!(node["group"], json!("Server"));
        assert_eq!(node["destructive"], json!(true));
    }

    #[test]
    fn a_subcommand_belongs_to_the_group_of_its_parent() {
        let node = super::command(&["model", "list"]).expect("the command exists");
        assert_eq!(node["group"], json!("Server"));
    }
}
