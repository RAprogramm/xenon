// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The description a dry run prints: the change a command would make, and the
//! command that makes it for real.
//!
//! Every command that changes the machine carries `--dry-run`, and every one
//! of them describes the change through the three functions here, so the words
//! stay one across the commands. A description opens with a heading that names
//! the change and marks it a dry run, carries the lines that name the files,
//! the folder, and the space, and closes with the command the user runs to
//! make the change happen.
//!
//! The description is plain text on stdout. None of the commands that carry
//! `--dry-run` answers with `--json`, so there is no second shape to keep in
//! step with it.

use super::scheme;

/// Open a dry-run description with its heading.
///
/// # Arguments
///
/// * `what` — the change, in the words of the command: `Install`, `Remove`.
pub fn open(what: &str) {
    let colors = scheme();
    println!("{}", colors.colorize("bold", &format!("{what} (dry-run)")));
}

/// One line of a dry-run description, beside the heading.
///
/// The line belongs on stdout with the heading; `info` belongs on stderr
/// beside the work of the command.
///
/// # Arguments
///
/// * `text` — the line, with its own wording and its own indentation.
pub fn note(text: &str) {
    println!("  {text}");
}

/// Close a dry-run description: nothing changed, and the command that does it.
///
/// # Arguments
///
/// * `command` — the command the user runs, with the arguments it needs.
/// * `purpose` — what running that command does, in the reader's words.
pub fn close(command: &str, purpose: &str) {
    println!("Nothing changed. Run `{command}` to {purpose}.");
}
