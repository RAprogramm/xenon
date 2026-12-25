// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The command that finds a command.

use crate::{
    cli::{
        find,
        output::{field_w, find_document, hint, print_json_result}
    },
    error::{AppError, AppResult}
};

/// The width the path column keeps when every hit is short.
const MIN_WIDTH: usize = 10;

/// Print the commands the word reaches.
///
/// # Arguments
///
/// * `word` — the word to look for.
/// * `json` — whether the command answers with one JSON document.
///
/// # Errors
///
/// Returns [`AppError::CommandNotFound`] when no command matches the word, so
/// a search that reaches nothing fails with the code of its class instead of
/// an empty success.
pub fn run(word: &str, json: bool) -> AppResult<()> {
    let hits = find::search(word);
    let Some(first) = hits.first() else {
        return Err(AppError::CommandNotFound {
            command: word.to_string()
        });
    };
    if json {
        print_json_result(Ok(find_document(&hits)))?;
        return Ok(());
    }
    report(&hits);
    hint(&format!(
        "Next: `xenon schema {}` describes it.",
        first.path
    ));
    Ok(())
}

/// Print the hits: the path of each command and its line of purpose.
fn report(hits: &[find::Hit]) {
    let width = hits
        .iter()
        .map(|hit| hit.path.chars().count())
        .max()
        .unwrap_or(MIN_WIDTH)
        .max(MIN_WIDTH);
    for hit in hits {
        field_w(&hit.path, &hit.about, width);
    }
}
