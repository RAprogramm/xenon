// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! One command of the tree as the schema describes it: its name, the group it
//! sits under, its arguments with their types and defaults, and the
//! subcommands under it.
//!
//! Every field is read out of the clap definition, so no name, description, or
//! default is written twice. The arguments carry what clap knows about each of
//! them — the long and the short name, whether the argument is positional, how
//! many values it takes, the choices it accepts, and the default it holds.

use clap::{Arg, Command};
use serde_json::{Value, json};

use super::{join, marks, text};

/// The node one command becomes.
///
/// # Arguments
///
/// * `command` — the clap command the node describes.
/// * `root` — the name of the binary, the first word of every path.
/// * `relative` — the command names under the binary, empty at the root.
/// * `group` — the group the command sits under.
pub(super) fn of(
    command: &Command,
    root: &str,
    relative: &str,
    group: Option<&'static str>
) -> Value {
    json!({
        "name": command.get_name(),
        "path": path(root, relative),
        "group": group,
        "about": text(command.get_about()),
        "long_about": text(command.get_long_about()),
        "aliases": aliases(command),
        "hidden": command.is_hide_set(),
        "destructive": marks::destructive(relative),
        "arguments": arguments(command),
        "subcommands": children(command, root, relative, group)
    })
}

/// The node of every subcommand, in the order the help lists them.
pub(super) fn children(
    command: &Command,
    root: &str,
    relative: &str,
    group: Option<&'static str>
) -> Vec<Value> {
    super::subcommands(command)
        .into_iter()
        .map(|sub| {
            let path = join(relative, sub.get_name());
            let own = marks::group(relative, sub.get_name(), group);
            of(sub, root, &path, own)
        })
        .collect()
}

/// The alternative names a command answers to, visible and hidden alike.
pub(super) fn aliases(command: &Command) -> Vec<String> {
    command.get_all_aliases().map(str::to_string).collect()
}

/// The arguments a command takes, flags and positionals alike.
fn arguments(command: &Command) -> Vec<Value> {
    command.get_arguments().map(argument).collect()
}

/// The node one argument becomes.
fn argument(arg: &Arg) -> Value {
    let values = choices(arg);
    json!({
        "name": arg.get_id().as_str(),
        "long": arg.get_long().map(ToString::to_string),
        "short": arg.get_short().map(|short| short.to_string()),
        "positional": arg.is_positional(),
        "takes_value": arg.get_action().takes_values(),
        "multiple": multiple(arg),
        "required": arg.is_required_set(),
        "type": kind(arg, &values),
        "value_name": value_name(arg),
        "values": values,
        "default": default(arg),
        "hidden": arg.is_hide_set(),
        "about": text(arg.get_help())
    })
}

/// The path of a command under the binary, the binary name in front.
fn path(root: &str, relative: &str) -> String {
    if relative.is_empty() {
        root.to_string()
    } else {
        format!("{root} {relative}")
    }
}

/// The choices an argument accepts, empty when it takes any value.
fn choices(arg: &Arg) -> Vec<String> {
    arg.get_possible_values()
        .iter()
        .map(|choice| choice.get_name().to_string())
        .collect()
}

/// Whether the argument takes more than one value.
fn multiple(arg: &Arg) -> bool {
    arg.get_num_args()
        .is_some_and(|range| range.takes_values() && range.max_values() > 1)
}

/// The default the argument holds, none when it has no default.
fn default(arg: &Arg) -> Option<String> {
    arg.get_default_values()
        .first()
        .map(|value| value.to_string_lossy().into_owned())
}

/// The type of the argument: a switch, a fixed set of choices, or one value.
///
/// The parser clap holds for an argument is opaque to anything outside the
/// crate, so the type stops at what clap can answer: whether the argument takes
/// a value at all, and whether that value comes from a fixed list. The name the
/// help prints for the value travels beside it in [`value_name`].
fn kind(arg: &Arg, values: &[String]) -> &'static str {
    if !arg.get_action().takes_values() {
        "flag"
    } else if values.is_empty() {
        "value"
    } else {
        "enum"
    }
}

/// The name the help prints for the value an argument takes.
///
/// A switch takes no value, so it carries no name of its own even though clap
/// derives a display name for it.
fn value_name(arg: &Arg) -> Option<String> {
    if !arg.get_action().takes_values() {
        return None;
    }
    arg.get_value_names()?.first().map(ToString::to_string)
}

#[cfg(test)]
mod tests {
    use clap::{Command, CommandFactory};

    use super::of;
    use crate::cli::args::Cli;

    /// The built command tree, as the schema reads it.
    fn tree() -> Command {
        let mut command = Cli::command();
        command.build();
        command
    }

    /// The node of the command at a path of names.
    fn node(path: &[&str]) -> serde_json::Value {
        let command = tree();
        let mut current = &command;
        for name in path {
            current = current
                .get_subcommands()
                .find(|sub| sub.get_name() == *name)
                .expect("the command exists");
        }
        let relative = path.join(" ");
        of(current, "xenon", &relative, None)
    }

    #[test]
    fn a_command_node_carries_its_name_and_its_aliases() {
        let node = node(&["model"]);
        assert_eq!(node["name"], serde_json::json!("model"));
        assert_eq!(node["path"], serde_json::json!("xenon model"));
        assert_eq!(node["aliases"], serde_json::json!(["models"]));
        assert_eq!(node["destructive"], serde_json::json!(false));
    }

    #[test]
    fn a_removal_is_marked_destructive() {
        let node = node(&["model", "remove"]);
        assert_eq!(node["destructive"], serde_json::json!(true));
    }

    #[test]
    fn an_argument_carries_its_type_its_choices_and_its_default() {
        let node = node(&["model", "list"]);
        let filter = argument(&node, "filter");
        assert_eq!(filter["type"], serde_json::json!("enum"));
        assert_eq!(filter["default"], serde_json::json!("all"));
        assert!(
            filter["values"]
                .as_array()
                .is_some_and(|values| values.contains(&serde_json::json!("installed")))
        );
    }

    #[test]
    fn a_switch_is_a_flag_and_a_value_argument_carries_its_name() {
        let node = node(&["config", "list"]);
        assert_eq!(argument(&node, "limit")["type"], serde_json::json!("value"));
        assert_eq!(
            argument(&node, "limit")["value_name"],
            serde_json::json!("N")
        );
        assert_eq!(argument(&node, "json")["type"], serde_json::json!("flag"));
        assert_eq!(
            argument(&node, "json")["takes_value"],
            serde_json::json!(false)
        );
    }

    /// The node of one argument of a command node, by its id.
    fn argument<'a>(node: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
        node["arguments"]
            .as_array()
            .expect("the arguments")
            .iter()
            .find(|arg| arg["name"] == name)
            .unwrap_or_else(|| panic!("the {name} argument"))
    }
}
