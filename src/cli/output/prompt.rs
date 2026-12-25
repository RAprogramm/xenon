// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The prompts the CLI asks the user during setup and confirmation.
//!
//! A question belongs on stderr, because stdout carries the data of the
//! command. The answer belongs to whoever is at the terminal: a run without
//! one fails instead of taking the default answer, and a command that has its
//! own `--yes` never reaches the question at all.

use std::{
    io::{self, IsTerminal, Write, stdin},
    sync::atomic::{AtomicBool, Ordering}
};

use crate::error::{AppError, AppResult};

/// Whether this run refused the questions.
///
/// The `--no-input` flag sets it. A pipe and a closed terminal are the other
/// half of the same answer: neither carries a reply.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// Refuse the questions for the rest of this run.
///
/// The dispatcher calls this when the command line carries `--no-input`. Every
/// question after it fails instead of taking the default answer.
pub fn refuse_questions() {
    REFUSED.store(true, Ordering::Relaxed);
}

/// Whether a question can be put to the user on this run.
///
/// A terminal is the answer to "may I ask", and `--no-input` takes it back. A
/// command that would ask on either half fails instead of guessing, so a
/// piped or scheduled run never acts on an answer nobody gave.
#[must_use]
pub fn can_ask() -> bool {
    !REFUSED.load(Ordering::Relaxed) && stdin().is_terminal()
}

/// The failure a question raises when no one can answer it.
///
/// # Arguments
///
/// * `prompt` — the question that went unanswered.
fn unanswered(prompt: &str) -> AppError {
    AppError::InputRequired {
        question: prompt.trim().to_string()
    }
}

/// Put one question on stderr and read the answer from standard input.
///
/// # Arguments
///
/// * `prompt` — the question, without its bracketed hint.
/// * `hint` — the bracketed hint that shows the shape of the answer.
///
/// # Returns
///
/// The line the reader typed, trimmed of its newline and its spaces.
///
/// # Errors
///
/// Returns an error when no one can answer the question, or when standard
/// input cannot be read.
fn read_answer(prompt: &str, hint: &str) -> AppResult<String> {
    if !can_ask() {
        return Err(unanswered(prompt));
    }
    let mut err = io::stderr();
    let _ = err.write_all(format!("  {prompt} {hint}: ").as_bytes());
    let _ = err.flush();
    let mut input = String::new();
    stdin().read_line(&mut input)?;
    Ok(input.trim().to_string())
}

/// Repeat the line that tells the reader the answer does not fit.
///
/// # Arguments
///
/// * `note` — the line to repeat on stderr.
fn repeat(note: &str) {
    let _ = io::stderr().lock().write_all(note.as_bytes());
}

/// Prompt for a string with default.
///
/// # Arguments
///
/// * `prompt` — the question to ask.
/// * `default` — the value used when the answer is empty.
///
/// # Returns
///
/// The answer of the user.
///
/// # Errors
///
/// Returns an error when no one can answer the question, or when the terminal
/// cannot be read or written.
pub fn ask(prompt: &str, default: &str) -> AppResult<String> {
    let hint = format!("[{default}]");
    let input = read_answer(prompt, &hint)?;
    Ok(if input.is_empty() {
        default.to_string()
    } else {
        input
    })
}

/// Prompt for a number with default.
///
/// # Arguments
///
/// * `prompt` — the question to ask.
/// * `default` — the value used when the answer is empty.
///
/// # Returns
///
/// The answer of the user.
///
/// # Errors
///
/// Returns an error when no one can answer the question, or when the terminal
/// cannot be read or written.
pub fn ask_number(prompt: &str, default: u64) -> AppResult<u64> {
    loop {
        let input = ask(prompt, &default.to_string())?;
        if let Ok(number) = input.parse() {
            return Ok(number);
        }
        repeat("  Please enter a number.\n");
    }
}

/// Prompt for yes/no with default.
///
/// The default answers an empty reply from a reader who is there. A run with no
/// reader fails instead: the question goes unanswered and the command stops
/// before it acts on it.
///
/// # Arguments
///
/// * `prompt` — the question to ask.
/// * `default_yes` — the answer used when the reply is empty.
///
/// # Returns
///
/// The answer of the user.
///
/// # Errors
///
/// Returns an error when no one can answer the question, or when the terminal
/// cannot be read or written.
pub fn ask_yes_no(prompt: &str, default_yes: bool) -> AppResult<bool> {
    let hint = if default_yes { "[Y/n]" } else { "[y/N]" };
    loop {
        let input = read_answer(prompt, hint)?.to_lowercase();
        if input.is_empty() {
            return Ok(default_yes);
        }
        match input.as_str() {
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => repeat("  Please enter y/n\n")
        }
    }
}

/// Mask a secret for display, keeping only the edges.
///
/// Keys of 8 characters or fewer are fully masked.
///
/// # Arguments
///
/// * `value` — the secret to mask.
///
/// # Returns
///
/// The masked secret (first 4 chars + `...` + last 4 chars, or asterisks if
/// shorter than 9 characters).
#[must_use]
pub fn mask_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() < 9 {
        return "*".repeat(chars.len());
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars.iter().rev().take(4).rev().collect();
    format!("{head}...{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exit::Failure;

    #[test]
    fn the_unanswered_question_names_the_flag_that_answers_it() {
        let error = unanswered("  Halogen Flash is running. Stop it to upgrade? ");
        let message = error.to_string();
        assert!(
            message.contains("Halogen Flash is running. Stop it to upgrade?"),
            "{message}"
        );
        assert!(message.contains("--yes"), "{message}");
    }

    #[test]
    fn an_unanswered_question_is_the_argument_class() {
        let error = unanswered("Proceed?");
        assert_eq!(Failure::of(&error), Failure::Argument);
        assert_eq!(error.code(), "input_required");
    }
}
