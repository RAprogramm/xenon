// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The command that describes the command tree.

use crate::{
    cli::{output::print_json_result, schema},
    error::AppResult
};

/// Print the whole tree, or the one command the caller named.
///
/// The command is always JSON: the document is the product, so it carries no
/// `--json` flag of its own.
///
/// # Arguments
///
/// * `path` — the command names the caller wrote, empty for the whole tree.
///
/// # Errors
///
/// Returns an error when no command sits at the named path.
pub fn run(path: &[String]) -> AppResult<()> {
    let names: Vec<&str> = path.iter().map(String::as_str).collect();
    let document = if names.is_empty() {
        schema::document()
    } else {
        schema::command(&names)?
    };
    print_json_result(Ok(document))
}
