// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU manifest loading and caching.

use std::sync::{Arc, LazyLock};

use tokio::sync::Mutex;

use crate::{
    config::Config,
    error::{AppError, AppResult},
    paths::cache_dir,
    registry::npu::NpuManifest
};

/// The file the cached manifest text lives in.
const MANIFEST_FILE: &str = "npu-manifest.txt";

/// The file the digest of the cached manifest's image lives in.
const DIGEST_FILE: &str = "npu-manifest.image";

/// The digest the local image carries.
///
/// # Arguments
///
/// * `image` — the image reference the configuration names.
///
/// # Errors
///
/// Returns an error when podman cannot run or the image is not on the
/// machine.
fn image_digest(image: &str) -> AppResult<String> {
    let output = std::process::Command::new("podman")
        .args(["image", "inspect", image, "--format", "{{.Id}}"])
        .output()?;

    if !output.status.success() {
        return Err(AppError::ImageNotFound {
            reference: image.to_string()
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The manifest text the image carries.
///
/// # Arguments
///
/// * `image` — the image reference the configuration names.
///
/// # Errors
///
/// Returns an error when podman cannot run or the image holds no manifest.
fn manifest_text(image: &str) -> AppResult<String> {
    let output = std::process::Command::new("podman")
        .args([
            "run",
            "--rm",
            "--pull=never",
            "--network",
            "none",
            "--entrypoint",
            "/bin/cat",
            image,
            "/opt/halogen/npu/models.txt"
        ])
        .output()?;

    if !output.status.success() {
        return Err(AppError::Generic {
            message: format!("the image {image} carries no NPU manifest")
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// The manifest of the configured image.
///
/// The disk cache answers when the image has not changed since the last
/// read; a cache that does not parse is replaced by a fresh read.
///
/// # Arguments
///
/// * `config` — the configuration naming the image.
///
/// # Errors
///
/// Returns an error when `HALOGEN_IMAGE` is unset, when the image is not on
/// the machine, or when its manifest cannot be read.
pub fn load_manifest_sync(config: &Config) -> AppResult<NpuManifest> {
    let image = config.configured_image()?;
    let digest = image_digest(&image)?;
    load_manifest_sync_with(&image, &digest)
}

/// The manifest of one image whose digest is already read.
///
/// The disk cache answers when the digest matches the cached one; a cache
/// that does not parse is replaced by a fresh read of the image.
///
/// # Arguments
///
/// * `image` — the image reference the configuration names.
/// * `digest` — the digest the local image carries.
///
/// # Errors
///
/// Returns an error when the image is not on the machine or its manifest
/// cannot be read.
fn load_manifest_sync_with(image: &str, digest: &str) -> AppResult<NpuManifest> {
    let dir = cache_dir();
    let manifest_file = dir.join(MANIFEST_FILE);
    let digest_file = dir.join(DIGEST_FILE);

    if std::fs::read_to_string(&digest_file).is_ok_and(|cached| cached == digest)
        && let Ok(content) = std::fs::read_to_string(&manifest_file)
        && let Ok(manifest) = NpuManifest::parse(&content)
    {
        return Ok(manifest);
    }

    let manifest = NpuManifest::parse(&manifest_text(image)?)?;

    std::fs::create_dir_all(&dir).ok();
    std::fs::write(&manifest_file, manifest.to_text()).ok();
    std::fs::write(&digest_file, digest).ok();

    Ok(manifest)
}

/// Run one blocking manifest call on the blocking pool, off the async
/// runtime threads.
///
/// # Errors
///
/// Returns an error when the blocking task could not run.
async fn run_blocking<T: Send + 'static>(
    call: impl FnOnce() -> AppResult<T> + Send + 'static
) -> AppResult<T> {
    tokio::task::spawn_blocking(call)
        .await
        .map_err(|error| AppError::Generic {
            message: format!("the manifest read could not run: {error}")
        })?
}

/// Manifest cache with image digest tracking.
pub struct ManifestCache {
    manifest:             Arc<Mutex<Option<NpuManifest>>>,
    current_image_digest: Arc<Mutex<Option<String>>>
}

impl ManifestCache {
    #[must_use]
    pub fn new() -> Self {
        Self {
            manifest:             Arc::new(Mutex::new(None)),
            current_image_digest: Arc::new(Mutex::new(None))
        }
    }

    /// Get the manifest: from memory when the image is unchanged, from the
    /// disk cache when only the process is new, from the image otherwise.
    ///
    /// # Errors
    ///
    /// Returns an error when `HALOGEN_IMAGE` is unset, when the image is not
    /// on the machine, or when its manifest cannot be read.
    pub async fn get(&self, config: &Config) -> AppResult<NpuManifest> {
        let image = config.configured_image()?;

        let image_for_digest = image.clone();
        let digest = run_blocking(move || image_digest(&image_for_digest)).await?;

        if let Some(manifest) = self.manifest.lock().await.clone()
            && self.current_image_digest.lock().await.as_deref() == Some(digest.as_str())
        {
            return Ok(manifest);
        }

        let digest_for_load = digest.clone();
        let manifest =
            run_blocking(move || load_manifest_sync_with(&image, &digest_for_load)).await?;
        *self.manifest.lock().await = Some(manifest.clone());
        *self.current_image_digest.lock().await = Some(digest);

        Ok(manifest)
    }
}

impl Default for ManifestCache {
    fn default() -> Self {
        Self::new()
    }
}

static MANIFEST_CACHE: LazyLock<ManifestCache> = LazyLock::new(ManifestCache::new);

/// Load the NPU manifest for the current image.
///
/// # Errors
///
/// Returns an error when the manifest cannot be loaded or parsed.
pub async fn load_manifest(config: &Config) -> AppResult<NpuManifest> {
    MANIFEST_CACHE.get(config).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_cache_folder_is_the_halogen_one() {
        assert!(cache_dir().to_string_lossy().contains("xenon"));
    }
}
