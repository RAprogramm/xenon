// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The container run: the podman command line and the host paths it
//! prepares before podman starts.

use super::{
    super::{mountpoints::prepare_mountpoints, secrets::store_api_key_secret},
    shapes::ContainerSpec
};
use crate::{config::Config, error::AppResult};

impl ContainerSpec {
    /// Build the full podman command line.
    #[must_use]
    pub fn to_command(&self) -> Vec<String> {
        let mut cmd = vec!["podman".to_string(), "run".to_string()];
        if self.rm {
            cmd.push("--rm".to_string());
        }
        if self.detach {
            cmd.push("-d".to_string());
        }
        cmd.push("--name".to_string());
        cmd.push(self.name.clone());
        cmd.extend(self.gpu_args.to_podman_args());
        cmd.extend(self.publish_args.to_podman_args());
        for dev in &self.devices {
            cmd.push("--device".to_string());
            cmd.push(dev.clone());
        }
        for (k, v) in &self.env {
            cmd.push("-e".to_string());
            cmd.push(format!("{k}={v}"));
        }
        for vol in &self.volumes {
            let mut spec = format!("{}:{}", vol.source.display(), vol.target);
            if vol.readonly {
                spec.push_str(":ro");
            }
            cmd.push("-v".to_string());
            cmd.push(spec);
        }
        for secret in &self.secrets {
            cmd.push("--secret".to_string());
            cmd.push(secret.to_podman_arg());
        }
        if let Some(driver) = &self.log_driver {
            cmd.push("--log-driver".to_string());
            cmd.push(driver.clone());
            if let Some(path) = &self.log_path {
                cmd.push("--log-opt".to_string());
                cmd.push(format!("path={}", path.display()));
            }
        }
        cmd.extend(self.extra_args.clone());
        cmd.push(self.image.clone());
        cmd
    }

    /// Prepare the host paths that the mounts need before podman starts.
    ///
    /// # Returns
    ///
    /// Nothing on success.
    ///
    /// # Errors
    ///
    /// Returns an error when a mountpoint under a read-only bind cannot be
    /// created safely.
    ///
    /// # Examples
    ///
    /// ```
    /// use xenon::registry::container::{ContainerSpec, PublishArgs};
    ///
    /// let spec = ContainerSpec {
    ///     name:         "example".to_string(),
    ///     image:        "example:latest".to_string(),
    ///     gpu_args:     Default::default(),
    ///     publish_args: PublishArgs {
    ///         bind_host:      "127.0.0.1".to_string(),
    ///         host_port:      8731,
    ///         container_port: 8731
    ///     },
    ///     env:          Vec::new(),
    ///     volumes:      Vec::new(),
    ///     devices:      Vec::new(),
    ///     secrets:      Vec::new(),
    ///     extra_args:   Vec::new(),
    ///     rm:           true,
    ///     detach:       true,
    ///     log_driver:   None,
    ///     log_path:     None
    /// };
    /// spec.prepare_mounts()?;
    /// # Ok::<(), xenon::error::AppError>(())
    /// ```
    pub fn prepare_mounts(&self) -> AppResult<()> {
        prepare_mountpoints(&self.volumes)
    }

    /// Write every secret the specification names into the podman store.
    ///
    /// # Arguments
    ///
    /// * `config` — the loaded configuration the secret values come from.
    ///
    /// # Errors
    ///
    /// Returns an error when podman refuses a secret.
    ///
    /// # Examples
    ///
    /// ```
    /// use xenon::{
    ///     config::Config,
    ///     registry::container::{ContainerSpec, PublishArgs}
    /// };
    ///
    /// let config = Config::default();
    /// let spec = ContainerSpec {
    ///     name:         "example".to_string(),
    ///     image:        "example:latest".to_string(),
    ///     gpu_args:     Default::default(),
    ///     publish_args: PublishArgs {
    ///         bind_host:      "127.0.0.1".to_string(),
    ///         host_port:      8731,
    ///         container_port: 8731
    ///     },
    ///     env:          Vec::new(),
    ///     volumes:      Vec::new(),
    ///     devices:      Vec::new(),
    ///     secrets:      Vec::new(),
    ///     extra_args:   Vec::new(),
    ///     rm:           true,
    ///     detach:       true,
    ///     log_driver:   None,
    ///     log_path:     None
    /// };
    /// spec.prepare_secrets(&config)?;
    /// # Ok::<(), xenon::error::AppError>(())
    /// ```
    pub fn prepare_secrets(&self, config: &Config) -> AppResult<()> {
        if self.secrets.is_empty() {
            return Ok(());
        }
        store_api_key_secret(config)
    }
}
