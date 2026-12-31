// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The report layer: the JSON schema version, the warning codes every
//! command shares, and the one place a failure is reported on.
//!
//! Every failure of the binary leaves through [`fail`], which picks the
//! channel from the command that ran and returns the exit code its class
//! owns. The two producers of an error document — the `--json` mode and the
//! terminal — read the same advice, so they never disagree.

use std::{
    io::{BufWriter, Write, stderr, stdout},
    process::ExitCode
};

use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    advice::advice,
    cli::output::{MARKER_WARN, scheme},
    error::AppError,
    exit::Failure
};

/// The version of the JSON contract every `--json` document carries.
///
/// Adding fields keeps the version; renaming or removing one bumps it.
pub const SCHEMA_VERSION: u32 = 2;

/// The code of one warning.
///
/// The codes live here, in one enum, so no command invents its own strings
/// and scripts can match on them across the whole CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningCode {
    /// The CLI binary is older than the source it was built from.
    BinaryOutdated,
    /// The engine image has a newer version upstream.
    EngineUpdateAvailable,
    /// The KV cache is nearly full.
    KvCacheHigh,
    /// The model the server runs differs from the selected one.
    ModelMismatch,
    /// Podman reports the container stopped while the engine still answers.
    ContainerStateDrift,
    /// One machine requirement the engine needs is not met.
    RequirementUnmet
}

/// One warning: what is wrong, and what to do about it.
#[derive(Debug, Clone, Serialize)]
pub struct Warning {
    /// The stable machine-readable code of the warning.
    pub code:    WarningCode,
    /// The warning in the words of the terminal.
    pub message: String,
    /// The command that fixes it, when there is one.
    pub hint:    Option<String>
}

impl Warning {
    /// Build one warning.
    ///
    /// # Arguments
    ///
    /// * `code` — the stable code of the warning.
    /// * `message` — the warning in human words.
    /// * `hint` — the command that fixes it, when there is one.
    #[must_use]
    pub const fn new(code: WarningCode, message: String, hint: Option<String>) -> Self {
        Self {
            code,
            message,
            hint
        }
    }
}

/// The error body the `--json` mode prints on stdout.
///
/// The code and the message stay where they were; `suggest` and `retryable`
/// are added beside them, so a script can branch on the class of the failure
/// and read the commands the reader could try.
///
/// # Arguments
///
/// * `error` — the failure to describe.
#[must_use]
pub fn error_document(error: &AppError) -> Value {
    let advice = advice(error);
    json!({
        "error": {
            "code": error.code(),
            "message": error.to_string(),
            "suggest": advice.suggest,
            "retryable": Failure::of(error).retryable()
        }
    })
}

/// Report one failure and return the exit code its class owns.
///
/// The `--json` mode keeps stdout for the document alone, so the failure goes
/// out as one JSON document there and nothing on stderr. The terminal reads
/// the plain lines on stderr instead, and stdout stays empty for a failure.
///
/// A failure the command already reported prints nothing here: it exists to
/// carry the exit code.
///
/// # Arguments
///
/// * `error` — the failure to report.
/// * `json` — whether the command answers with a document.
pub fn fail(error: &AppError, json: bool) -> ExitCode {
    tracing::error!(code = error.code(), %error, "the command failed");
    if !error.already_reported() {
        if json {
            println!("{}", error_document(error));
        } else {
            print_error_text(error);
        }
    }
    ExitCode::from(Failure::of(error).code())
}

/// Print one error on stderr: what failed, what to try, and what fixes it.
///
/// # Arguments
///
/// * `error` — the failure to report.
pub fn print_error_text(error: &AppError) {
    let advice = advice(error);
    let colors = scheme();
    let mut err = stderr().lock();
    let _ = writeln!(err, "Error: {error}");
    for line in &advice.suggest {
        let _ = writeln!(err, "{}", colors.colorize("dim", &format!("Try: {line}")));
    }
    if let Some(fix) = &advice.fix {
        let _ = writeln!(err, "{}", colors.colorize("dim", &format!("Fix: {fix}")));
    }
    let _ = err.flush();
}

/// Print one JSON document on stdout, indented for the eye and the parser.
///
/// # Arguments
///
/// * `value` — the document to print.
///
/// # Errors
///
/// Returns an error when the value cannot be serialized.
pub fn print_json<T: Serialize>(value: &T) -> crate::error::AppResult<()> {
    let text = serde_json::to_string_pretty(value)?;
    println!("{text}");
    Ok(())
}

/// Print the warnings of a report at the top, each with the command that
/// fixes it.
///
/// The warnings come first so the problems are the first thing the eye meets;
/// the message already carries the fix when its text names the command.
///
/// # Arguments
///
/// * `warnings` — the warnings to print; an empty list prints nothing.
/// * `colors` — the color scheme of the terminal.
pub fn print_warnings(warnings: &[Warning], colors: &crate::cli::output::ColorScheme) {
    if warnings.is_empty() {
        return;
    }
    let count = warnings.len();
    let noun = if count == 1 { "problem" } else { "problems" };
    let mut out = BufWriter::new(stdout().lock());
    let _ = writeln!(
        out,
        "  {} {count} {noun}",
        colors.colorize("yellow", MARKER_WARN)
    );
    for warning in warnings {
        let line = match &warning.hint {
            Some(hint) if !warning.message.contains(hint.as_str()) => {
                format!("{} — {}", warning.message, colors.colorize("dim", hint))
            }
            _ => warning.message.clone()
        };
        let _ = writeln!(out, "  {} {line}", colors.colorize("yellow", MARKER_WARN));
    }
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use std::process::ExitCode;

    use serde_json::json;

    use super::{error_document, fail};
    use crate::{error::AppError, exit::Failure};

    #[test]
    fn the_error_document_keeps_the_fields_that_were_there() {
        let error = AppError::ModelNotFound {
            key: String::from("qwen4-35")
        };
        let body = error_document(&error);
        let error_body = &body["error"];
        assert_eq!(error_body["code"], json!("model_not_found"));
        assert!(error_body["message"].is_string());
        assert!(error_body["suggest"].is_array());
        assert_eq!(error_body["retryable"], json!(false));
    }

    #[test]
    fn a_network_failure_is_the_one_that_may_work_again() {
        let error = AppError::NetworkError {
            message: String::from("connection reset")
        };
        assert_eq!(error_document(&error)["error"]["retryable"], json!(true));
    }

    #[test]
    fn the_failure_carries_the_code_of_its_class() {
        let error = AppError::ServerNotRunning;
        assert_eq!(
            fail(&error, true),
            ExitCode::from(Failure::ServerDown.code())
        );
    }
}
