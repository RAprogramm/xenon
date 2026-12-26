// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The search settings file, the secret and the config wiring.

use std::{
    fs::{create_dir_all, read_to_string, write},
    path::Path
};

use super::paths::{SETTINGS_FILE, search_dir, search_secret_path};
use crate::{
    config::{loader::rewrite_config_key, set_private_permissions},
    error::{AppError, AppResult},
    podman::podman_output
};

/// Generate search service settings.yml and secret.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn write_search_settings() -> AppResult<()> {
    let dir = search_dir();
    let secret_path = search_secret_path();
    create_dir_all(&dir)?;
    if let Err(error) = set_private_permissions(&dir) {
        if !lacks_rights(&error) {
            return Err(error);
        }
        reclaim_search_dir(&dir)?;
        set_private_permissions(&dir)?;
    }
    let secret = secret_or_fresh(&secret_path)?;
    let settings = format!(
        r#"use_default_settings: true
general:
  instance_name: "Halogen Search"
  contact_url: "mailto:halogen@localhost"
server:
  secret_key: "{secret}"
  limiter: false
search:
  formats:
    - html
    - json
"#
    );
    let settings_path = dir.join(SETTINGS_FILE);
    write(&settings_path, settings)?;
    set_private_permissions(&settings_path)?;
    if let Some(parent) = secret_path.parent() {
        set_private_permissions(parent)?;
    }
    Ok(())
}

/// The stored secret, or a fresh one written to the path.
///
/// An empty file counts as missing: a truncated or cleared secret would leave
/// the search service running with a blank key.
///
/// # Errors
///
/// Returns an error when the secret cannot be read, generated, or written.
fn secret_or_fresh(secret_path: &Path) -> AppResult<String> {
    match read_to_string(secret_path).map(|s| s.trim().to_string()) {
        Ok(secret) if !secret.is_empty() => Ok(secret),
        _ => {
            let secret = generate_secret()?;
            write(secret_path, &secret)?;
            set_private_permissions(secret_path)?;
            Ok(secret)
        }
    }
}

/// Whether an error says the operating system refused the right change.
const fn lacks_rights(error: &AppError) -> bool {
    matches!(
        error,
        AppError::IoError { code, .. }
            if *code == libc::EPERM || *code == libc::EACCES
    )
}

/// Take the settings directory back from the container's service user.
///
/// The `SearXNG` entrypoint chowns the mounted directory to its own user on
/// every start, which leaves the tool unable to make the directory private
/// or rewrite the settings inside it. Running the chown through
/// `podman unshare` maps the files back to the invoking user, the same
/// account the container runs as under rootless podman.
///
/// # Errors
///
/// Returns an error when `podman` refuses the chown.
fn reclaim_search_dir(dir: &Path) -> AppResult<()> {
    let output = podman_output(&["unshare", "chown", "-R", "0:0", &dir.display().to_string()])?;
    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: "podman unshare chown".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string()
        });
    }
    Ok(())
}

/// Check if config.env points to search service.
#[must_use]
pub fn is_search_configured(config: &crate::config::Config) -> bool {
    config.halogen_web_search_url.is_some()
        || config
            .halogen_extra_env
            .as_ref()
            .is_some_and(|s| s.contains("HALOGEN_WEB_SEARCH_URL="))
}

/// Build the search URL for `HALOGEN_WEB_SEARCH_URL`.
///
/// The search service takes the first port after the server's port, skipping
/// the two the server keeps for itself.
///
/// # Arguments
///
/// * `config` — loaded configuration.
///
/// # Returns
///
/// The base address of the search service.
///
/// # Errors
///
/// Returns an error when the engine port leaves no room for the search port.
pub fn build_search_url(config: &crate::config::Config) -> AppResult<String> {
    let search_port = search_port_for(config.server_port())?;
    Ok(format!("http://127.0.0.1:{search_port}"))
}

/// The port the search service listens on, past the engine ports.
///
/// # Arguments
///
/// * `port` — the port the engine listens on.
///
/// # Returns
///
/// The first port above `port` that is neither 8730 nor 8731.
///
/// # Errors
///
/// Returns an error when `port` is 65535: no port exists above it, and a
/// saturating pick would make the search service collide with the engine.
pub fn search_port_for(port: u16) -> AppResult<u16> {
    let mut search_port = port.checked_add(1).ok_or_else(|| AppError::Generic {
        message: format!(
            "the engine port {port} leaves no port for the search service; pick a lower engine port"
        )
    })?;
    while search_port == 8730 || search_port == 8731 {
        search_port = search_port.checked_add(1).ok_or_else(|| AppError::Generic {
            message: format!(
                "the engine port {port} leaves no port for the search service; pick a lower engine port"
            )
        })?;
    }
    Ok(search_port)
}

/// Update config.env to point to search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn enable_search_in_config(config_path: &Path, search_url: &str) -> AppResult<()> {
    let config = crate::config::Config::load_ignoring_unknown_keys(config_path)?;
    let extra_env = config.halogen_extra_env.unwrap_or_default();
    let mut pairs: Vec<String> = extra_env
        .split_whitespace()
        .filter(|pair| !pair.starts_with("HALOGEN_WEB_SEARCH_URL="))
        .map(std::string::ToString::to_string)
        .collect();
    pairs.push(format!("HALOGEN_WEB_SEARCH_URL={search_url}"));
    let new_extra = pairs.join(" ");
    rewrite_config_key(config_path, "HALOGEN_EXTRA_ENV", &new_extra)?;
    Ok(())
}

/// Generate a random secret for `SearXNG`.
fn generate_secret() -> AppResult<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| AppError::Generic {
        message: format!("failed to generate search secret: {e}")
    })?;
    Ok(hex::encode(bytes))
}

#[cfg(test)]
mod tests {

    use std::fs::write;
    #[test]
    fn test_build_search_url() {
        for port in [8731_u16, 8729, 8730] {
            let config = crate::config::Config {
                port: Some(port),
                ..crate::config::Config::default()
            };
            let url = super::build_search_url(&config).unwrap();
            assert_eq!(url, "http://127.0.0.1:8732");
        }
    }

    #[test]
    fn an_empty_secret_file_gets_a_fresh_secret() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret");
        write(&path, "   \n").unwrap();
        let secret = super::secret_or_fresh(&path).unwrap();
        assert_eq!(secret.len(), 64, "the fresh secret is 32 bytes of hex");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), secret);
    }

    #[test]
    fn a_stored_secret_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret");
        write(&path, "stored\n").unwrap();
        assert_eq!(super::secret_or_fresh(&path).unwrap(), "stored");
    }

    #[test]
    fn test_is_search_configured() {
        let mut config = crate::config::Config::default();
        assert!(!super::is_search_configured(&config));
        config.halogen_extra_env =
            Some("HALOGEN_WEB_SEARCH_URL=http://localhost:8732".to_string());
        assert!(super::is_search_configured(&config));
    }

    #[test]
    fn a_refused_right_reads_as_one_and_anything_else_as_none() {
        let refused = std::io::Error::from_raw_os_error(libc::EPERM);
        assert!(super::lacks_rights(&refused.into()));
        let denied = std::io::Error::from_raw_os_error(libc::EACCES);
        assert!(super::lacks_rights(&denied.into()));
        let missing = std::io::Error::from_raw_os_error(libc::ENOENT);
        assert!(!super::lacks_rights(&missing.into()));
    }
}
