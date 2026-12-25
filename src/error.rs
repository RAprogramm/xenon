// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Typed error handling for Xenon.

use masterror::{AppErrorKind, Error};

/// Application error type. All functions return `Result<T, AppError>`.
#[derive(Debug, Error)]
pub enum AppError {
    /// Config file not found
    #[error("config file not found: {path}")]
    ConfigNotFound { path: String },

    /// Config file malformed
    #[error("invalid config file {path}: {reason}")]
    ConfigInvalid { path: String, reason: String },

    /// Unknown setting key in config
    #[error("unknown setting key: {key}")]
    UnknownKey { key: String },

    /// Model not found in registry
    #[error("model not found in registry: {key}")]
    ModelNotFound { key: String },

    /// Podman command failed
    #[error("podman command '{command}' failed: {message}")]
    PodmanError { command: String, message: String },

    /// Weights directory missing
    #[error("model files directory not found: {path}")]
    WeightsDirMissing { path: String },

    /// Network error
    #[error("network error: {message}")]
    NetworkError { message: String },

    /// IO error — stores only the OS error code and message
    #[error("IO error (code {code}): {message}")]
    IoError { code: i32, message: String },

    /// Parse error
    #[error("parse error: {message}")]
    ParseError { message: String },

    /// Generic error
    #[error("{message}")]
    Generic { message: String },

    /// Image not found
    #[error("Halogen Flash is not downloaded: {reference}")]
    ImageNotFound { reference: String },

    /// NPU device not available
    #[error("NPU device not available: {device}")]
    NpuDeviceMissing { device: String },

    /// Insufficient resources (memory, disk)
    #[error("insufficient {resource}: have {have} GiB, need {need} GiB")]
    InsufficientResources {
        resource: String,
        have:     u64,
        need:     u64
    },

    /// No download tool on the machine
    #[error("No download tool found. Install {tools}.")]
    ToolNotFound { tools: String },

    /// The serve crosses the host-memory floor the server keeps free
    #[error("{message}")]
    HostFloorCrossed { message: String },

    /// Download failed
    #[error("download failed for {file}: {reason}")]
    DownloadFailed { file: String, reason: String },

    /// Permission denied
    #[error("permission denied: {details}")]
    PermissionDenied { details: String },

    /// Version parsing error
    #[error("version parse error: {details}")]
    VersionParseError { details: String },

    /// Server not running
    #[error("server not running")]
    ServerNotRunning,

    /// Search service not supported
    #[error("search not supported: {reason}")]
    SearchNotSupported { reason: String },

    /// Invalid argument
    #[error("invalid argument: {details}")]
    InvalidArgument { details: String },

    /// The model the command names is not on the machine
    #[error("{message}")]
    ModelNotInstalled { message: String },

    /// The setup preflight refuses to continue
    #[error("{message}")]
    SetupBlocked { message: String },

    /// The host checks a start depends on did not pass
    #[error("{failed} host checks failed, {warned} warned — run `xenon doctor` to see them")]
    HostChecksFailed { failed: usize, warned: usize },

    /// The command name the caller asked for is not one this tool has
    #[error("unknown command: {command}")]
    CommandNotFound { command: String },

    /// The command asked a question that no one could answer
    #[error("no one can answer \"{question}\". Run it in a terminal, or add --yes.")]
    InputRequired { question: String }
}

impl AppError {
    /// Whether the command already reported this failure itself.
    ///
    /// A command whose report is its product prints the verdict and returns
    /// the failure for its exit code alone, so the reader meets one statement
    /// of the problem and not two.
    #[must_use]
    pub const fn already_reported(&self) -> bool {
        matches!(self, Self::HostChecksFailed { .. })
    }

    /// The stable machine-readable code of the error.
    ///
    /// The `--json` mode prints these codes so scripts never parse the
    /// message text.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::ConfigNotFound {
                ..
            } => "config_not_found",
            Self::ConfigInvalid {
                ..
            } => "config_invalid",
            Self::UnknownKey {
                ..
            } => "unknown_key",
            Self::ModelNotFound {
                ..
            } => "model_not_found",
            Self::PodmanError {
                ..
            } => "podman_error",
            Self::WeightsDirMissing {
                ..
            } => "weights_dir_missing",
            Self::NetworkError {
                ..
            } => "network_error",
            Self::IoError {
                ..
            } => "io_error",
            Self::ParseError {
                ..
            } => "parse_error",
            Self::Generic {
                ..
            } => "generic",
            Self::ImageNotFound {
                ..
            } => "image_not_found",
            Self::NpuDeviceMissing {
                ..
            } => "npu_device_missing",
            Self::InsufficientResources {
                ..
            } => "insufficient_resources",
            Self::ToolNotFound {
                ..
            } => "tool_not_found",
            Self::HostFloorCrossed {
                ..
            } => "host_floor_crossed",
            Self::DownloadFailed {
                ..
            } => "download_failed",
            Self::PermissionDenied {
                ..
            } => "permission_denied",
            Self::VersionParseError {
                ..
            } => "version_parse_error",
            Self::ServerNotRunning => "server_not_running",
            Self::SearchNotSupported {
                ..
            } => "search_not_supported",
            Self::InvalidArgument {
                ..
            } => "invalid_argument",
            Self::ModelNotInstalled {
                ..
            } => "model_not_installed",
            Self::SetupBlocked {
                ..
            } => "setup_blocked",
            Self::HostChecksFailed {
                ..
            } => "host_checks_failed",
            Self::CommandNotFound {
                ..
            } => "command_not_found",
            Self::InputRequired {
                ..
            } => "input_required"
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(source: std::io::Error) -> Self {
        let code = source.raw_os_error().unwrap_or(0);
        if code == 0 && source.kind() == std::io::ErrorKind::PermissionDenied {
            return Self::PermissionDenied {
                details: source.to_string()
            };
        }
        Self::IoError {
            code,
            message: source.to_string()
        }
    }
}

impl From<reqwest::Error> for AppError {
    fn from(source: reqwest::Error) -> Self {
        Self::NetworkError {
            message: source.to_string()
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(source: serde_json::Error) -> Self {
        Self::ParseError {
            message: source.to_string()
        }
    }
}

impl From<toml::ser::Error> for AppError {
    fn from(source: toml::ser::Error) -> Self {
        Self::ParseError {
            message: source.to_string()
        }
    }
}

impl From<toml::de::Error> for AppError {
    fn from(source: toml::de::Error) -> Self {
        Self::ParseError {
            message: source.to_string()
        }
    }
}

/// Map a domain error into the masterror taxonomy for transports and telemetry.
impl From<AppError> for masterror::AppError {
    fn from(source: AppError) -> Self {
        let kind = match &source {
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
            | AppError::NpuDeviceMissing {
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
            }
            | AppError::ServerNotRunning => AppErrorKind::NotFound,
            AppError::ConfigInvalid {
                ..
            }
            | AppError::UnknownKey {
                ..
            }
            | AppError::VersionParseError {
                ..
            }
            | AppError::InvalidArgument {
                ..
            }
            | AppError::InputRequired {
                ..
            } => AppErrorKind::Validation,
            AppError::PodmanError {
                ..
            } => AppErrorKind::Service,
            AppError::NetworkError {
                ..
            }
            | AppError::DownloadFailed {
                ..
            } => AppErrorKind::Network,
            AppError::PermissionDenied {
                ..
            } => AppErrorKind::Forbidden,
            AppError::InsufficientResources {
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
            } => AppErrorKind::BadRequest,
            AppError::Generic {
                ..
            }
            | AppError::IoError {
                ..
            } => AppErrorKind::Internal,
            AppError::SearchNotSupported {
                ..
            } => AppErrorKind::NotImplemented,
            AppError::ParseError {
                ..
            } => AppErrorKind::Deserialization
        };
        Self::new(kind, source.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
