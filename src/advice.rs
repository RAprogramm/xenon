// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What a failure tells the reader to do next.
//!
//! A failure names the near miss it found: a model one letter off from an
//! installed one, a setting one misspelling away from a real key. The advice
//! layer reads the error, matches its name against the models and the
//! settings this machine knows, and answers with the commands to try.

pub mod near;

use near::closest_word;

use crate::{
    config::fields,
    error::AppError,
    registry::{MODEL_KEYS, local}
};

/// The line that answers a failure about a model: the command that lists them.
const LIST_MODELS: &str = "`xenon model list` shows the models on this machine";

/// The line that answers a failure about a setting: the command that lists
/// them.
const LIST_SETTINGS: &str = "`xenon config list` shows the settings";

/// The line that answers a failure about a command: the help that lists them.
const LIST_COMMANDS: &str = "`xenon --help` lists every command";

/// What to do after a failure: what to try, and the line that fixes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Advice {
    /// The commands or the values the reader could try instead.
    pub suggest: Vec<String>,
    /// The one line that says what to do, when there is one.
    pub fix:     Option<String>
}

impl Advice {
    /// One line of advice: the command that fixes the failure.
    fn fix_line(line: &str) -> Self {
        Self {
            suggest: Vec::new(),
            fix:     Some(String::from(line))
        }
    }
}

/// The advice for one failure.
///
/// # Arguments
///
/// * `error` — the failure the reader just met.
#[must_use]
pub fn advice(error: &AppError) -> Advice {
    match error {
        AppError::ModelNotFound {
            key
        } => not_found_model(key, "use", LIST_MODELS),
        AppError::ModelNotInstalled {
            message
        } => Advice {
            suggest: installed_model_near(message).map_or_else(Vec::new, |name| {
                vec![format!("`xenon model install {name}`")]
            }),
            fix:     Some(String::from(LIST_MODELS))
        },
        AppError::UnknownKey {
            key
        } => unknown_setting(key),
        AppError::ServerNotRunning => Advice::fix_line("`xenon start` starts the server"),
        AppError::PodmanError {
            ..
        }
        | AppError::InsufficientResources {
            ..
        }
        | AppError::HostFloorCrossed {
            ..
        }
        | AppError::SetupBlocked {
            ..
        } => Advice::fix_line("`xenon doctor` checks what the machine is missing"),
        AppError::NpuDeviceMissing {
            ..
        } => Advice::fix_line("`xenon model npu host-check` checks the NPU host"),
        AppError::ConfigNotFound {
            ..
        } => Advice::fix_line("`xenon init` sets the machine up"),
        AppError::PermissionDenied {
            ..
        } => Advice::fix_line("`xenon config path` names the file your user cannot write"),
        AppError::ConfigInvalid {
            ..
        } => Advice::fix_line(LIST_SETTINGS),
        AppError::CommandNotFound {
            ..
        } => Advice::fix_line(LIST_COMMANDS),
        _ => Advice::default()
    }
}

/// The advice for a model name the machine does not hold.
///
/// # Arguments
///
/// * `text` — the message or the name the command was given.
/// * `verb` — the model subcommand the reader would run with the near miss.
/// * `fix` — the standing command for a failure of this kind.
fn not_found_model(text: &str, verb: &str, fix: &str) -> Advice {
    let known = model_names();
    let names: Vec<&str> = known.iter().map(String::as_str).collect();
    let near = near_miss(text, &names);
    Advice {
        suggest: near.map_or_else(Vec::new, |name| {
            vec![format!("`xenon model {verb} {name}`")]
        }),
        fix:     Some(String::from(fix))
    }
}

/// The model name the message points at, when one is installed.
fn installed_model_near(message: &str) -> Option<String> {
    let owned = model_names();
    let names: Vec<&str> = owned.iter().map(String::as_str).collect();
    near_miss(message, &names).map(str::to_string)
}

/// The advice for a setting key no setting carries.
fn unknown_setting(key: &str) -> Advice {
    let owned = fields::all_keys();
    let near = near_miss(key, &owned);
    Advice {
        suggest: near.map_or_else(Vec::new, |name| vec![format!("`xenon config get {name}`")]),
        fix:     Some(String::from(LIST_SETTINGS))
    }
}

/// The near miss the text points at, when it is not the text itself.
///
/// A name the machine already knows earns no suggestion. Telling the reader to
/// run the command they just ran says nothing, and the command the advice
/// builds from such a name is the one that failed.
///
/// # Arguments
///
/// * `text` — the name or the message the failure carries.
/// * `candidates` — the names the suggestion comes from.
fn near_miss<'a>(text: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let near = closest_word(text, candidates)?;
    (!near.eq_ignore_ascii_case(text.trim())).then_some(near)
}

/// Every model name this machine knows: the stock catalog and the added ones.
fn model_names() -> Vec<String> {
    let mut names: Vec<String> = MODEL_KEYS
        .iter()
        .map(|key| key.as_str().to_string())
        .collect();
    names.extend(
        local::load()
            .unwrap_or_default()
            .iter()
            .map(|entry| entry.model.key.clone())
    );
    names
}

#[cfg(test)]
mod tests {
    use super::{Advice, advice};
    use crate::error::AppError;

    #[test]
    fn a_missing_model_names_the_command_that_lists_them() {
        let error = AppError::ModelNotFound {
            key: String::from("nothing-like-this")
        };
        let advice = advice(&error);
        assert_eq!(
            advice.fix.as_deref(),
            Some("`xenon model list` shows the models on this machine")
        );
        assert!(advice.suggest.is_empty(), "{:?}", advice.suggest);
    }

    #[test]
    fn a_misspelled_model_is_suggested_with_the_command_that_uses_it() {
        let error = AppError::ModelNotFound {
            key: String::from("qwen4-35")
        };
        let advice = advice(&error);
        assert!(
            advice.suggest.iter().any(|line| line.contains("qwen4-35b")),
            "{:?}",
            advice.suggest
        );
    }

    #[test]
    fn a_stopped_server_points_at_the_command_that_starts_it() {
        let error = AppError::ServerNotRunning;
        assert_eq!(
            advice(&error).fix.as_deref(),
            Some("`xenon start` starts the server")
        );
    }

    #[test]
    fn an_error_with_no_advice_stays_quiet() {
        let error = AppError::NetworkError {
            message: String::from("connection reset")
        };
        assert_eq!(
            advice(&error),
            Advice::default(),
            "the message already says it"
        );
    }

    #[test]
    fn a_key_that_exists_suggests_nothing() {
        let error = AppError::UnknownKey {
            key: String::from("HALOGEN_CTX")
        };
        let advice = advice(&error);
        assert!(
            advice.suggest.is_empty(),
            "the advice must not name the command that just failed: {:?}",
            advice.suggest
        );
        assert_eq!(
            advice.fix.as_deref(),
            Some("`xenon config list` shows the settings")
        );
    }

    #[test]
    fn a_misspelled_setting_is_suggested_with_the_command_that_reads_it() {
        let error = AppError::UnknownKey {
            key: String::from("HALOGEN_CTXX")
        };
        let advice = advice(&error);
        assert!(
            advice
                .suggest
                .iter()
                .any(|line| line.contains("HALOGEN_CTX")),
            "{:?}",
            advice.suggest
        );
    }

    #[test]
    fn a_model_the_machine_knows_is_not_suggested_back() {
        let error = AppError::ModelNotFound {
            key: String::from("qwen4-35b")
        };
        assert!(
            advice(&error).suggest.is_empty(),
            "the advice must not name the command that just failed"
        );
    }
}
