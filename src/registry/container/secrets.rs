// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! How the API key reaches the container without the process arguments.

use std::path::PathBuf;

use super::spec::non_empty;
use crate::{
    config::Config,
    error::{AppError, AppResult},
    podman::secret_replace
};

/// The name of the podman secret that carries the API key.
pub const API_KEY_SECRET: &str = "xenon-halogen-api-key";

/// The path the API key takes inside the container.
pub const API_KEY_TARGET: &str = "/run/secrets/halogen-api-key";

/// The permissions of the mounted API key file.
pub const API_KEY_MODE: &str = "0400";

/// A podman secret the container is created with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretMount {
    /// The name of the secret in the podman store.
    pub name:   String,
    /// The path the secret takes inside the container.
    pub target: String,
    /// The permissions of the mounted file.
    pub mode:   String
}

impl SecretMount {
    /// The argument podman takes for one secret.
    ///
    /// # Returns
    ///
    /// The `--secret` value: the mount type, the target path, and the mode.
    ///
    /// # Examples
    ///
    /// ```
    /// use xenon::registry::container::SecretMount;
    ///
    /// let mount = SecretMount {
    ///     name:   "key".to_string(),
    ///     target: "/run/secrets/key".to_string(),
    ///     mode:   "0400".to_string()
    /// };
    /// assert_eq!(
    ///     mount.to_podman_arg(),
    ///     "key,type=mount,target=/run/secrets/key,uid=0,gid=0,mode=0400"
    /// );
    /// ```
    #[must_use]
    pub fn to_podman_arg(&self) -> String {
        format!(
            "{name},type=mount,target={target},uid=0,gid=0,mode={mode}",
            name = self.name,
            target = self.target,
            mode = self.mode
        )
    }
}

/// The way the configured API key reaches the container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiKeyDelivery {
    /// A podman secret mounted at the target path.
    Secret(SecretMount),
    /// A host file the configuration names, bound at the target path.
    HostFile {
        /// The file on the host.
        host:   PathBuf,
        /// The path the file takes inside the container.
        target: String
    }
}

/// Resolve the delivery of the configured API key.
///
/// A `HALOGEN_API_KEY_FILE` setting names a host file that is bound into the
/// container as it is. A `HALOGEN_API_KEY` setting travels as a podman secret:
/// the value is written to the store through the standard input and mounted
/// read-only, so neither the command line nor the container metadata carries
/// it.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
///
/// # Returns
///
/// `None` when the configuration names no key.
///
/// # Errors
///
/// Returns an error when `HALOGEN_API_KEY_FILE` names a missing file.
///
/// # Examples
///
/// ```
/// use xenon::{config::Config, registry::container::api_key_delivery};
///
/// let config = Config::default();
/// let delivery = api_key_delivery(&config)?;
/// assert!(delivery.is_none());
/// # Ok::<(), xenon::error::AppError>(())
/// ```
pub fn api_key_delivery(config: &Config) -> AppResult<Option<ApiKeyDelivery>> {
    if let Some(file) = non_empty(config.halogen_api_key_file.as_deref()) {
        let host = PathBuf::from(file);
        if !host.is_file() {
            return Err(AppError::Generic {
                message: format!(
                    "HALOGEN_API_KEY_FILE names a missing file: {}",
                    host.display()
                )
            });
        }
        return Ok(Some(ApiKeyDelivery::HostFile {
            host,
            target: API_KEY_TARGET.to_string()
        }));
    }
    match non_empty(config.halogen_api_key.as_deref()) {
        None => Ok(None),
        Some(_) => Ok(Some(ApiKeyDelivery::Secret(SecretMount {
            name:   API_KEY_SECRET.to_string(),
            target: API_KEY_TARGET.to_string(),
            mode:   API_KEY_MODE.to_string()
        })))
    }
}

/// Write the key the configuration holds into the podman secret store.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
///
/// # Errors
///
/// Returns an error when podman refuses the secret.
pub fn store_api_key_secret(config: &Config) -> AppResult<()> {
    let Some(key) = non_empty(config.halogen_api_key.as_deref()) else {
        return Ok(());
    };
    secret_replace(API_KEY_SECRET, key)
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::*;

    #[test]
    fn a_secret_mount_formats_its_podman_argument() {
        let mount = SecretMount {
            name:   API_KEY_SECRET.to_string(),
            target: API_KEY_TARGET.to_string(),
            mode:   API_KEY_MODE.to_string()
        };
        assert_eq!(
            mount.to_podman_arg(),
            "xenon-halogen-api-key,type=mount,target=/run/secrets/halogen-api-key,uid=0,gid=0,mode=0400"
        );
    }

    #[test]
    fn a_config_without_a_key_needs_no_delivery() {
        let config = Config::default();
        assert_eq!(api_key_delivery(&config).unwrap(), None);
    }

    #[test]
    fn an_empty_key_needs_no_delivery() {
        let config = Config {
            halogen_api_key: Some("   ".to_string()),
            ..Config::default()
        };
        assert_eq!(api_key_delivery(&config).unwrap(), None);
    }

    #[test]
    fn a_key_configured_without_a_file_takes_the_secret() {
        let config = Config {
            halogen_api_key: Some("secret".to_string()),
            ..Config::default()
        };
        let delivery = api_key_delivery(&config).unwrap();
        assert_eq!(
            delivery,
            Some(ApiKeyDelivery::Secret(SecretMount {
                name:   API_KEY_SECRET.to_string(),
                target: API_KEY_TARGET.to_string(),
                mode:   API_KEY_MODE.to_string()
            }))
        );
    }

    #[test]
    fn a_key_file_takes_the_host_file() {
        let file = tempfile::TempDir::new().unwrap();
        let host = file.path().join("key");
        write(&host, b"secret").unwrap();
        let config = Config {
            halogen_api_key: Some("secret".to_string()),
            halogen_api_key_file: Some(host.display().to_string()),
            ..Config::default()
        };
        let delivery = api_key_delivery(&config).unwrap();
        assert_eq!(
            delivery,
            Some(ApiKeyDelivery::HostFile {
                host,
                target: API_KEY_TARGET.to_string()
            })
        );
    }

    #[test]
    fn a_missing_key_file_refuses_the_start() {
        let config = Config {
            halogen_api_key_file: Some("/definitely/missing/key".to_string()),
            ..Config::default()
        };
        let error = api_key_delivery(&config).unwrap_err();
        assert!(error.to_string().contains("missing file"));
    }
}
