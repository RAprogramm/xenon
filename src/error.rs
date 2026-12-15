// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Typed error handling for Halogen Flash.

use masterror::{AppCode, AppErrorKind, Error};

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

    /// Model already running
    #[error("model already running: {key}")]
    ModelAlreadyRunning { key: String },

    /// Podman command failed
    #[error("podman command '{command}' failed: {message}")]
    PodmanError { command: String, message: String },

    /// Weights directory missing
    #[error("model files directory not found: {path}")]
    WeightsDirMissing { path: String },

    /// Weight file missing
    #[error("weight file missing: {file}")]
    WeightFileMissing { file: String },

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

    /// Container not found
    #[error("container not found: {name}")]
    ContainerNotFound { name: String },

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

    /// Download failed
    #[error("download failed for {file}: {reason}")]
    DownloadFailed { file: String, reason: String },

    /// Checksum mismatch
    #[error("checksum mismatch for {file}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        file:     String,
        expected: String,
        actual:   String
    },

    /// Operation cancelled by user
    #[error("operation cancelled")]
    Cancelled,

    /// Permission denied
    #[error("permission denied: {details}")]
    PermissionDenied { details: String },

    /// Version parsing error
    #[error("version parse error: {details}")]
    VersionParseError { details: String },

    /// Setup already running
    #[error("setup is already running")]
    SetupRunning,

    /// Server not running
    #[error("server not running")]
    ServerNotRunning,

    /// Search service not supported
    #[error("search not supported: {reason}")]
    SearchNotSupported { reason: String },

    /// Invalid argument
    #[error("invalid argument: {details}")]
    InvalidArgument { details: String }
}

impl AppError {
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
            Self::ModelAlreadyRunning {
                ..
            } => "model_already_running",
            Self::PodmanError {
                ..
            } => "podman_error",
            Self::WeightsDirMissing {
                ..
            } => "weights_dir_missing",
            Self::WeightFileMissing {
                ..
            } => "weight_file_missing",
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
            Self::ContainerNotFound {
                ..
            } => "container_not_found",
            Self::ImageNotFound {
                ..
            } => "image_not_found",
            Self::NpuDeviceMissing {
                ..
            } => "npu_device_missing",
            Self::InsufficientResources {
                ..
            } => "insufficient_resources",
            Self::DownloadFailed {
                ..
            } => "download_failed",
            Self::ChecksumMismatch {
                ..
            } => "checksum_mismatch",
            Self::Cancelled => "cancelled",
            Self::PermissionDenied {
                ..
            } => "permission_denied",
            Self::VersionParseError {
                ..
            } => "version_parse_error",
            Self::SetupRunning => "setup_running",
            Self::ServerNotRunning => "server_not_running",
            Self::SearchNotSupported {
                ..
            } => "search_not_supported",
            Self::InvalidArgument {
                ..
            } => "invalid_argument"
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(source: std::io::Error) -> Self {
        Self::IoError {
            code:    source.raw_os_error().unwrap_or(-1),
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
        let code = match &source {
            AppError::ConfigNotFound {
                ..
            }
            | AppError::ModelNotFound {
                ..
            }
            | AppError::WeightsDirMissing {
                ..
            }
            | AppError::WeightFileMissing {
                ..
            }
            | AppError::ContainerNotFound {
                ..
            }
            | AppError::ImageNotFound {
                ..
            }
            | AppError::NpuDeviceMissing {
                ..
            }
            | AppError::ServerNotRunning => AppCode::NotFound,
            AppError::ConfigInvalid {
                ..
            }
            | AppError::UnknownKey {
                ..
            }
            | AppError::ChecksumMismatch {
                ..
            }
            | AppError::VersionParseError {
                ..
            }
            | AppError::InvalidArgument {
                ..
            } => AppCode::Validation,
            AppError::ModelAlreadyRunning {
                ..
            }
            | AppError::SetupRunning => AppCode::Conflict,
            AppError::PodmanError {
                ..
            } => AppCode::Service,
            AppError::NetworkError {
                ..
            }
            | AppError::DownloadFailed {
                ..
            } => AppCode::Network,
            AppError::PermissionDenied {
                ..
            } => AppCode::Forbidden,
            AppError::InsufficientResources {
                ..
            } => AppCode::BadRequest,
            AppError::Cancelled
            | AppError::Generic {
                ..
            }
            | AppError::IoError {
                ..
            } => AppCode::Internal,
            AppError::SearchNotSupported {
                ..
            } => AppCode::NotImplemented,
            AppError::ParseError {
                ..
            } => AppCode::Deserialization
        };
        let kind = match code.as_str() {
            "NOT_FOUND" => AppErrorKind::NotFound,
            "VALIDATION" => AppErrorKind::Validation,
            "CONFLICT" => AppErrorKind::Conflict,
            "SERVICE" => AppErrorKind::Service,
            "NETWORK" => AppErrorKind::Network,
            "FORBIDDEN" => AppErrorKind::Forbidden,
            "BAD_REQUEST" => AppErrorKind::BadRequest,
            "NOT_IMPLEMENTED" => AppErrorKind::NotImplemented,
            "DESERIALIZATION" => AppErrorKind::Deserialization,
            _ => AppErrorKind::Internal
        };
        Self::new(kind, source.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
