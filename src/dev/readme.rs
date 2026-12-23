// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The command table in README.md, generated from the plugin command files.
//!
//! The plugin command files hold the category, the description, and the
//! argument hint of every command. The README table is built from them, so
//! the table cannot drift from the commands that exist.

use std::{
    fs::{read_dir, read_to_string, write},
    path::{Path, PathBuf}
};

use crate::{
    cli::output::ok,
    dev::repo_root,
    error::{AppError, AppResult}
};

/// The marker that opens the generated section.
const MARK_OPEN: &str = "<!-- commands:start -->";
/// The marker that closes the generated section.
const MARK_CLOSE: &str = "<!-- commands:end -->";

/// One plugin command.
#[derive(Debug, Clone)]
pub struct PluginCommand {
    /// The command name, taken from the file name.
    pub name:          String,
    /// The category the command belongs to.
    pub category:      String,
    /// The one-line description.
    pub description:   String,
    /// The argument hint, when the command takes arguments.
    pub argument_hint: Option<String>,
    /// The alternative names of the command.
    pub aliases:       Option<String>,
    /// The sort order inside the category.
    pub order:         i64
}

/// The categories read in one stable order, so the table never mixes them.
const CATEGORY_ORDER: &[&str] = &["Server", "Models", "Setup", "Help"];

/// The rank of a category in the reading order.
fn category_rank(category: &str) -> usize {
    CATEGORY_ORDER
        .iter()
        .position(|known| *known == category)
        .unwrap_or(CATEGORY_ORDER.len())
}

/// Read the front matter of a plugin command file.
fn parse_front_matter(content: &str) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    let mut lines = content.lines();
    if lines.next().map(str::trim) != Some("---") {
        return fields;
    }
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            fields.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    fields
}

/// Read one plugin command file.
pub(crate) fn read_command(path: &Path) -> AppResult<PluginCommand> {
    let content = read_to_string(path)?;
    let fields = parse_front_matter(&content);
    let value = |key: &str| {
        fields
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    };
    let name = path
        .file_stem()
        .map_or_default(|stem| stem.to_string_lossy().to_string());
    Ok(PluginCommand {
        name,
        category: value("category").unwrap_or_else(|| "Other".to_string()),
        description: value("description").unwrap_or_default(),
        argument_hint: value("argument-hint"),
        aliases: value("aliases"),
        order: value("order")
            .and_then(|order| order.parse().ok())
            .unwrap_or(50)
    })
}

/// Read every plugin command file.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn read_plugin_commands(root: &Path) -> AppResult<Vec<PluginCommand>> {
    let directory = root.join(".claude-plugin/commands");
    let entries = read_dir(&directory).map_err(|error| AppError::Generic {
        message: format!("cannot read {}: {error}", directory.display())
    })?;
    let mut commands = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) == Some("md") {
            commands.push(read_command(&path)?);
        }
    }
    commands.sort_by(|left, right| {
        category_rank(&left.category)
            .cmp(&category_rank(&right.category))
            .then(left.order.cmp(&right.order))
            .then(left.name.cmp(&right.name))
    });
    Ok(commands)
}

/// Build the markdown table of the commands.
#[must_use]
pub fn build_table(commands: &[PluginCommand]) -> String {
    let mut table = String::from("| Category | Command | Description |\n");
    table.push_str("|---|---|---|\n");
    for command in commands {
        let mut usage = format!("/xenon:{}", command.name);
        if let Some(hint) = &command.argument_hint {
            usage.push(' ');
            usage.push_str(hint);
        }
        if let Some(aliases) = &command.aliases {
            usage.push_str(" (");
            usage.push_str(aliases);
            usage.push(')');
        }
        let description = if command.description.is_empty() {
            "-".to_string()
        } else {
            command.description.replace('\n', " ").replace('|', "\\|")
        };
        let row = format!(
            "| {category} | `{usage}` | {description} |\n",
            category = command.category.replace('|', "\\|"),
            usage = usage.replace('|', "\\|")
        );
        table.push_str(&row);
    }
    table
}

/// The bounds of the generated section in the README, when both markers sit
/// in the right order.
fn section_bounds(content: &str) -> Option<(usize, usize)> {
    let (start, end) = (content.find(MARK_OPEN)?, content.find(MARK_CLOSE)?);
    (end >= start).then_some((start + MARK_OPEN.len(), end))
}

/// Replace the generated section in the README.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn update_readme(root: &Path, table: &str) -> AppResult<bool> {
    let path = root.join("README.md");
    let content = read_to_string(&path)?;
    let Some((start, end)) = section_bounds(&content) else {
        let reversed = content
            .find(MARK_OPEN)
            .zip(content.find(MARK_CLOSE))
            .is_some_and(|(open, close)| close < open);
        let message = if reversed {
            "README.md has the command table markers in the wrong order.".to_string()
        } else {
            format!("README.md has no command table markers ({MARK_OPEN} / {MARK_CLOSE}).")
        };
        return Err(AppError::Generic {
            message
        });
    };
    let head = &content[..start];
    let tail = &content[end..];
    let updated = format!("{head}\n{table}\n{tail}");
    if updated == content {
        return Ok(false);
    }
    write(&path, updated)?;
    Ok(true)
}

/// Report whether the README holds the table the commands build.
///
/// # Arguments
///
/// * `root` — the repository that holds README.md.
/// * `table` — the table built from the command files.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn readme_matches(root: &Path, table: &str) -> AppResult<bool> {
    let content = read_to_string(root.join("README.md"))?;
    let Some((start, end)) = section_bounds(&content) else {
        return Ok(false);
    };
    let section = &content[start..end];
    Ok(section.trim() == table.trim())
}

/// The repository root that holds the plugin command files.
fn root() -> PathBuf {
    repo_root()
}

/// Rebuild the command table in README.md.
///
/// # Arguments
///
/// * `check` — report whether the table matches instead of writing it.
///
/// # Returns
///
/// `Ok(true)` when the table was written or already matches.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run(check: bool) -> AppResult<bool> {
    let root = root();
    let commands = read_plugin_commands(&root)?;
    let table = build_table(&commands);
    if check {
        let matches = readme_matches(&root, &table)?;
        if !matches {
            return Err(AppError::Generic {
                message: "the command table is stale — run `xenon dev readme` and commit it"
                    .to_string()
            });
        }
        ok("The command table in README.md is in place.");
        return Ok(true);
    }
    if update_readme(&root, &table)? {
        ok("The command table in README.md was rebuilt.");
    } else {
        ok("The command table in README.md is in place.");
    }
    Ok(true)
}
