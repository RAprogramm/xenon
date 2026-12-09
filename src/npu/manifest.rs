// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU manifest loading and caching.

use std::{
    path::PathBuf,
    sync::{Arc, LazyLock}
};

use tokio::sync::Mutex;

use crate::{
    config::Config,
    error::{AppError, AppResult},
    registry::npu::NpuManifest
};

/// Manifest cache with image digest tracking.
pub struct ManifestCache {
    cache_path:           PathBuf,
    cache_image_path:     PathBuf,
    manifest:             Arc<Mutex<Option<NpuManifest>>>,
    current_image_digest: Arc<Mutex<Option<String>>>
}

impl ManifestCache {
    #[must_use]
    pub fn new() -> Self {
        let cache_dir = dirs::cache_dir()
            .or_else(|| dirs::home_dir().map(|home| home.join(".cache")))
            .unwrap_or_else(|| PathBuf::from(".cache"))
            .join("halogen-flash");

        Self {
            cache_path:           cache_dir.join("npu-manifest.txt"),
            cache_image_path:     cache_dir.join("npu-manifest.image"),
            manifest:             Arc::new(Mutex::new(None)),
            current_image_digest: Arc::new(Mutex::new(None))
        }
    }

    /// Get the manifest, loading from cache or image if needed.
    ///
    /// # Errors
    ///
    /// Returns an error when `HALOGEN_IMAGE` is unset, when the image digest or
    /// manifest cannot be read, or when the manifest cannot be parsed.
    pub async fn get(&self, config: &Config) -> AppResult<NpuManifest> {
        let image = config
            .halogen_image
            .as_ref()
            .ok_or_else(|| AppError::ConfigInvalid {
                path:   config
                    .source_path
                    .as_ref()
                    .map_or_default(|p| p.display().to_string()),
                reason: "HALOGEN_IMAGE not set".to_string()
            })?;

        let image_digest = Self::get_image_digest(image)?;

        let cached_digest = self.current_image_digest.lock().await.clone();
        let manifest = self.manifest.lock().await.clone();

        if let Some(manifest) = manifest
            && cached_digest == Some(image_digest.clone())
        {
            return Ok(manifest);
        }

        if cached_digest == Some(image_digest.clone()) && self.cache_path.exists() {
            let content = tokio::fs::read_to_string(&self.cache_path).await?;
            let manifest = NpuManifest::parse(&content)?;
            *self.manifest.lock().await = Some(manifest.clone());
            return Ok(manifest);
        }

        let manifest = Self::read_manifest_from_image(image)?;
        *self.manifest.lock().await = Some(manifest.clone());
        let image_digest_clone = image_digest.clone();
        *self.current_image_digest.lock().await = Some(image_digest);

        if let Some(parent) = self.cache_path.parent() {
            tokio::fs::create_dir_all(parent).await.ok();
        }
        tokio::fs::write(&self.cache_path, manifest.to_text())
            .await
            .ok();
        tokio::fs::write(&self.cache_image_path, &image_digest_clone)
            .await
            .ok();

        Ok(manifest)
    }

    fn get_image_digest(image: &str) -> AppResult<String> {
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

    fn read_manifest_from_image(image: &str) -> AppResult<NpuManifest> {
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
                message: "Failed to read NPU manifest from image".to_string()
            });
        }

        let content = String::from_utf8_lossy(&output.stdout);
        NpuManifest::parse(&content)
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

/// Force refresh the manifest cache.
///
/// # Errors
///
/// Returns an error when the manifest cannot be loaded or parsed.
pub async fn refresh_manifest(config: &Config) -> AppResult<NpuManifest> {
    *MANIFEST_CACHE.manifest.lock().await = None;
    *MANIFEST_CACHE.current_image_digest.lock().await = None;
    load_manifest(config).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_manifest_cache_creation() {
        let cache = ManifestCache::new();
        assert!(
            cache
                .cache_path
                .to_string_lossy()
                .contains("npu-manifest.txt")
        );
    }
}
