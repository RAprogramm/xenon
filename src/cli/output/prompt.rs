// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The prompts the CLI asks the user during setup and confirmation.

use std::io::{self, Write};

use crate::error::AppResult;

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
/// Returns an error when the terminal cannot be read or written.
pub fn ask(prompt: &str, default: &str) -> AppResult<String> {
    print!("  {prompt} [{default}]: ");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let input = input.trim();
    Ok(if input.is_empty() {
        default.to_string()
    } else {
        input.to_string()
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
/// Returns an error when the terminal cannot be read or written.
pub fn ask_number(prompt: &str, default: u64) -> AppResult<u64> {
    loop {
        let input = ask(prompt, &default.to_string())?;
        if let Ok(number) = input.parse() {
            return Ok(number);
        }
        let _ = io::stderr().lock().write_all(b"  Please enter a number.\n");
    }
}

/// Prompt for yes/no with default.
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
/// Returns an error when the terminal cannot be read or written.
pub fn ask_yes_no(prompt: &str, default_yes: bool) -> AppResult<bool> {
    let hint = if default_yes { "[Y/n]" } else { "[y/N]" };
    loop {
        print!("  {prompt} {hint}: ");
        io::stdout().flush()?;
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let input = input.trim().to_lowercase();
        if input.is_empty() {
            return Ok(default_yes);
        }
        match input.as_str() {
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => {
                let _ = io::stderr().lock().write_all(b"  Please enter y/n\n");
            }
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
