// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The exit codes the binary returns, and the class each code stands for.
//!
//! A script can tell one failure from another by the code alone, without
//! reading the message. clap owns two codes and the tool keeps both: a usage
//! error exits 2, and a failure no class covers exits 1. Every other class
//! takes a code of its own, so the mapping lives here and nowhere else.
//!
//! # The codes
//!
//! | Code | Class | What failed |
//! |---|---|---|
//! | 0 | — | the command finished |
//! | 1 | `unexpected` | an error no class covers |
//! | 2 | — | a usage error, owned by clap |
//! | 3 | `argument` | an argument, a setting, a value, or an answer does not fit |
//! | 4 | `not_found` | the model, the file, the tool does not exist |
//! | 5 | `server_down` | the server is not running, or it refused the command |
//! | 6 | `cannot_run` | the machine cannot run what was asked for |
//! | 7 | `network` | the network failed; the command may work again later |
//! | 8 | `permission` | the command has no permission to do what it asks |

use std::process::ExitCode;

use crate::error::AppError;

/// The code of a command that finished.
pub const SUCCESS: u8 = 0;

/// The code a usage error exits with; clap owns it and reports it itself.
pub const USAGE: u8 = 2;

/// One class of failure, and the exit code the class returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// An error no class covers, the code a generic failure exits with.
    Unexpected,
    /// An argument, a setting, a value, or an answer does not fit.
    Argument,
    /// The model, the file, the image, or the tool does not exist.
    NotFound,
    /// The server is not running, or it refused the command.
    ServerDown,
    /// The machine cannot run what the command asked for.
    CannotRun,
    /// The network failed, so the command may work when it runs again.
    Network,
    /// The command has no permission to do what it asks.
    Permission
}

impl Failure {
    /// The numeric exit code of the class.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Unexpected => 1,
            Self::Argument => 3,
            Self::NotFound => 4,
            Self::ServerDown => 5,
            Self::CannotRun => 6,
            Self::Network => 7,
            Self::Permission => 8
        }
    }

    /// Whether running the same command again may succeed.
    ///
    /// Only a failed network wait earns the answer: every other class needs
    /// the reader to change something first — an argument, an install, a
    /// start, a permission.
    #[must_use]
    pub const fn retryable(self) -> bool {
        matches!(self, Self::Network)
    }

    /// The class an error belongs to.
    ///
    /// The mapping follows what the reader has to do about the error, not
    /// which part of the code raised it: an unknown setting and an argument
    /// that does not parse both need a corrected command.
    #[must_use]
    pub const fn of(error: &AppError) -> Self {
        match error {
            AppError::UnknownKey {
                ..
            }
            | AppError::ConfigInvalid {
                ..
            }
            | AppError::InvalidArgument {
                ..
            }
            | AppError::ParseError {
                ..
            }
            | AppError::VersionParseError {
                ..
            }
            | AppError::SearchNotSupported {
                ..
            }
            | AppError::InputRequired {
                ..
            } => Self::Argument,
            AppError::ConfigNotFound {
                ..
            }
            | AppError::ModelNotFound {
                ..
            }
            | AppError::WeightsDirMissing {
                ..
            }
            | AppError::ImageNotFound {
                ..
            }
            | AppError::ToolNotFound {
                ..
            }
            | AppError::ModelNotInstalled {
                ..
            }
            | AppError::CommandNotFound {
                ..
            } => Self::NotFound,
            AppError::ServerNotRunning
            | AppError::PodmanError {
                ..
            } => Self::ServerDown,
            AppError::NpuDeviceMissing {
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
            }
            | AppError::HostChecksFailed {
                ..
            } => Self::CannotRun,
            AppError::NetworkError {
                ..
            }
            | AppError::DownloadFailed {
                ..
            } => Self::Network,
            AppError::PermissionDenied {
                ..
            } => Self::Permission,
            AppError::IoError {
                ..
            }
            | AppError::Generic {
                ..
            } => Self::Unexpected
        }
    }
}

impl From<Failure> for ExitCode {
    fn from(value: Failure) -> Self {
        Self::from(value.code())
    }
}

#[cfg(test)]
mod tests {
    use super::{Failure, USAGE};
    use crate::error::AppError;

    #[test]
    fn the_classes_keep_the_codes_clap_owns_free() {
        let codes: Vec<u8> = [
            Failure::Unexpected,
            Failure::Argument,
            Failure::NotFound,
            Failure::ServerDown,
            Failure::CannotRun,
            Failure::Network,
            Failure::Permission
        ]
        .iter()
        .map(|class| class.code())
        .collect();
        assert_eq!(codes, vec![1, 3, 4, 5, 6, 7, 8]);
        assert!(!codes.contains(&USAGE), "clap owns {USAGE}");
    }

    #[test]
    fn only_the_network_wait_is_retryable() {
        for class in [
            Failure::Unexpected,
            Failure::Argument,
            Failure::NotFound,
            Failure::ServerDown,
            Failure::CannotRun,
            Failure::Permission
        ] {
            assert!(!class.retryable(), "{class:?} is not retryable");
        }
        assert!(Failure::Network.retryable());
    }

    #[test]
    fn every_error_lands_in_one_class() {
        let errors = [
            AppError::ServerNotRunning,
            AppError::ModelNotFound {
                key: String::from("qwen4-35")
            },
            AppError::NetworkError {
                message: String::from("timeout")
            }
        ];
        let classes: Vec<Failure> = errors.iter().map(Failure::of).collect();
        assert_eq!(
            classes,
            vec![Failure::ServerDown, Failure::NotFound, Failure::Network]
        );
    }
}
