// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Write the server API key into the startup file of the shell that runs it.

use std::{
    fs::{create_dir_all, read_to_string, set_permissions},
    path::{Path, PathBuf}
};

use crate::{cli::args::ShellKind, error::AppResult, paths::write_private_atomic};

/// The environment variable the key lives in.
pub const KEY_VAR: &str = "HALOGEN_API_KEY";

/// The comment that marks the managed line in a startup file.
const COMMENT: &str = "# Halogen Flash server API key";

/// The startup file and the managed line for one shell.
struct ShellTarget {
    path:   PathBuf,
    marker: String,
    line:   String
}

/// Write the key into the detected shell's startup file.
///
/// Returns the file that holds the key, or `None` when no shell or no startup
/// file is known for it.
///
/// # Errors
///
/// Returns an error when the file cannot be created or written.
pub fn write_api_key(key: &str) -> AppResult<Option<PathBuf>> {
    let Some(kind) = ShellKind::detect() else {
        return Ok(None);
    };
    let Some(home) = dirs::home_dir() else {
        return Ok(None);
    };
    let Some(target) = target_for(kind, &home, key) else {
        return Ok(None);
    };
    let content = match read_to_string(&target.path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into())
    };
    let updated = replace_or_append(&content, &target.marker, &target.line, COMMENT);
    if updated != content {
        if let Some(parent) = target.path.parent()
            && !parent.exists()
        {
            create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        write_private_atomic(&target.path, &updated)?;
    }
    Ok(Some(target.path))
}

/// The startup file and the managed line for one shell, when it has one.
fn target_for(kind: ShellKind, home: &Path, key: &str) -> Option<ShellTarget> {
    let quoted = format!("\"{key}\"");
    match kind {
        ShellKind::Nushell => Some(ShellTarget {
            path:   home.join(".config/nushell/config.nu"),
            marker: format!("$env.{KEY_VAR}"),
            line:   format!("$env.{KEY_VAR} = {quoted}")
        }),
        ShellKind::Bash | ShellKind::Zsh => {
            let file = match kind {
                ShellKind::Bash => ".bashrc",
                _ => ".zshrc"
            };
            Some(ShellTarget {
                path:   home.join(file),
                marker: format!("export {KEY_VAR}="),
                line:   format!("export {KEY_VAR}={quoted}")
            })
        }
        ShellKind::Fish => Some(ShellTarget {
            path:   home.join(".config/fish/config.fish"),
            marker: format!("set -gx {KEY_VAR}"),
            line:   format!("set -gx {KEY_VAR} {quoted}")
        }),
        ShellKind::Elvish | ShellKind::Powershell => None
    }
}

/// Replace the managed line in place, or append it under the comment.
///
/// A line only counts as the managed one when the marker ends at a word
/// boundary, so `HALOGEN_API_KEY_FILE` survives a rotation aimed at
/// `HALOGEN_API_KEY`.
fn replace_or_append(content: &str, marker: &str, line: &str, comment: &str) -> String {
    let mut out = String::with_capacity(content.len() + line.len() + comment.len() + 2);
    let mut replaced = false;
    for entry in content.lines() {
        let trimmed = entry.trim_start();
        let managed = trimmed.starts_with(marker)
            && matches!(
                trimmed[marker.len()..].chars().next(),
                None | Some('=' | ' ' | '\t')
            );
        if managed {
            out.push_str(line);
            out.push('\n');
            replaced = true;
        } else {
            out.push_str(entry);
            out.push('\n');
        }
    }
    if !replaced {
        if !content.ends_with('\n') && !content.is_empty() {
            out.push('\n');
        }
        if !content.contains(comment) {
            out.push_str(comment);
            out.push('\n');
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_replace_existing_line_in_place() {
        let content = format!("{COMMENT}\n$env.{KEY_VAR} = \"old\"\nsource x\n");
        let out = replace_or_append(
            &content,
            &format!("$env.{KEY_VAR}"),
            &format!("$env.{KEY_VAR} = \"new\""),
            COMMENT
        );
        assert_eq!(
            out,
            format!("{COMMENT}\n$env.{KEY_VAR} = \"new\"\nsource x\n")
        );
    }

    #[test]
    fn test_append_when_marker_missing() {
        let content = "alias ll='ls -la'\n";
        let out = replace_or_append(
            content,
            &format!("export {KEY_VAR}="),
            &format!("export {KEY_VAR}=\"new\""),
            COMMENT
        );
        assert_eq!(
            out,
            format!("alias ll='ls -la'\n{COMMENT}\nexport {KEY_VAR}=\"new\"\n")
        );
    }

    #[test]
    fn test_append_does_not_duplicate_existing_comment() {
        let content = format!("{COMMENT}\n");
        let out = replace_or_append(
            &content,
            &format!("export {KEY_VAR}="),
            &format!("export {KEY_VAR}=\"new\""),
            COMMENT
        );
        assert_eq!(out, format!("{COMMENT}\nexport {KEY_VAR}=\"new\"\n"));
    }

    #[test]
    fn test_a_key_file_line_is_left_alone() {
        let content = format!("set -gx {KEY_VAR}_FILE /run/secrets/halogen-key\n");
        let out = replace_or_append(
            &content,
            &format!("set -gx {KEY_VAR}"),
            &format!("set -gx {KEY_VAR} = \"new\""),
            COMMENT
        );
        assert_eq!(
            out,
            format!(
                "set -gx {KEY_VAR}_FILE /run/secrets/halogen-key\n{COMMENT}\nset -gx {KEY_VAR} = \"new\"\n"
            )
        );
    }

    #[test]
    fn test_missing_line_gets_appended() {
        let content = "source a\nsource b\n";
        let out = replace_or_append(content, "nothing-matches", "line", COMMENT);
        assert!(out.starts_with("source a\n"));
        assert!(out.ends_with("line\n"));
    }

    #[test]
    fn test_unchanged_content_gains_only_the_line() {
        let content = format!("{COMMENT}\n$env.{KEY_VAR} = \"same\"\n");
        let out = replace_or_append(
            &content,
            &format!("$env.{KEY_VAR}"),
            &format!("$env.{KEY_VAR} = \"same\""),
            COMMENT
        );
        assert_eq!(out, content);
    }
}
