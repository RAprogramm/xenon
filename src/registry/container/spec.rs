// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The container specification podman starts from.

use std::path::{Path, PathBuf};

use super::args::{GpuArgs, PublishArgs};
use crate::{
    config::Config,
    error::{AppError, AppResult},
    registry::{MAIN_CONTAINER, models::ModelKey}
};

pub struct NpuMount {
    /// The NPU model ids the server serves.
    pub ids:    String,
    /// The NPU device the container uses.
    pub device: String,
    /// The folder that holds the NPU weights.
    pub dir:    PathBuf
}

/// Container specification for a model.
#[derive(Debug, Clone)]
pub struct ContainerSpec {
    pub name:         String,
    pub image:        String,
    pub gpu_args:     GpuArgs,
    pub publish_args: PublishArgs,
    pub env:          Vec<(String, String)>,
    pub volumes:      Vec<VolumeSpec>,
    pub devices:      Vec<String>,
    pub extra_args:   Vec<String>,
    pub rm:           bool,
    pub detach:       bool,
    pub log_driver:   Option<String>,
    pub log_path:     Option<PathBuf>
}

/// The value as a trimmed string, when it carries anything.
fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

#[derive(Debug, Clone)]
pub struct VolumeSpec {
    pub source:   PathBuf,
    pub target:   String,
    pub readonly: bool
}

impl ContainerSpec {
    /// The host-path mounts the configuration asks for, when it does.
    ///
    /// Three settings name a host path the engine reads in the container:
    /// the prompt cache, the request records, and a chat template. Each
    /// mounts at its own container path and the env names that path. A
    /// directory that cannot be created skips its mount with a warning,
    /// because a cache that silently stays in RAM is the failure the
    /// upstream warns about.
    fn push_host_path_mounts(
        config: &Config,
        env: &mut Vec<(String, String)>,
        volumes: &mut Vec<VolumeSpec>
    ) {
        const CACHE_TARGET: &str = "/cache";
        const RECORDS_TARGET: &str = "/records";
        const TEMPLATE_TARGET: &str = "/templates/chat-template.jinja";

        let mut push_dir = |env: &mut Vec<(String, String)>,
                            volumes: &mut Vec<VolumeSpec>,
                            key: &str,
                            host: &str,
                            target: &str,
                            env_key: &str| {
            let host = std::path::PathBuf::from(host);
            if let Err(error) = std::fs::create_dir_all(&host) {
                crate::cli::output::warn(&format!(
                    "the directory for {key} stays unused: {error}"
                ));
                return;
            }
            env.push((env_key.to_string(), target.to_string()));
            volumes.push(VolumeSpec {
                source:   host,
                target:   target.to_string(),
                readonly: false
            });
        };

        if let Some(dir) = non_empty(config.halogen_cache_dir.as_deref()) {
            push_dir(
                env,
                volumes,
                "the prompt cache",
                dir,
                CACHE_TARGET,
                "HALOGEN_CACHE_DIR"
            );
        }
        if let Some(dir) = non_empty(config.halogen_record_dir.as_deref()) {
            push_dir(
                env,
                volumes,
                "the request records",
                dir,
                RECORDS_TARGET,
                "HALOGEN_RECORD_DIR"
            );
        }
        if let Some(file) = non_empty(config.halogen_chat_template.as_deref()) {
            let host = std::path::PathBuf::from(file);
            if host.is_file() {
                env.push((
                    "HALOGEN_CHAT_TEMPLATE".to_string(),
                    TEMPLATE_TARGET.to_string()
                ));
                volumes.push(VolumeSpec {
                    source:   host,
                    target:   TEMPLATE_TARGET.to_string(),
                    readonly: true
                });
            } else {
                crate::cli::output::warn(&format!(
                    "the chat template {} stays unused: it is not a file",
                    host.display()
                ));
            }
        }
    }

    /// The environment the main model runs with.
    fn main_model_env(config: &Config, kv8: bool) -> Vec<(String, String)> {
        let mut env = vec![
            (
                "HALOGEN_DOWNLOAD".to_string(),
                crate::weights::HF_REPO_ID.to_string()
            ),
            (
                "HALOGEN_KV_SLOTS".to_string(),
                config
                    .get::<u32>("HALOGEN_KV_SLOTS", "HALOGEN_KV_SLOTS", 4)
                    .to_string()
            ),
        ];

        if kv8 {
            env.push(("HALOGEN_KV8".to_string(), "1".to_string()));
        }

        if let Some(value) = config.halogen_kv_pool_positions {
            env.push(("HALOGEN_KV_POOL_POSITIONS".to_string(), value.to_string()));
        }
        if let Some(value) = config.halogen_ctx {
            env.push(("HALOGEN_CTX".to_string(), value.to_string()));
        }
        if let Some(value) = &config.halogen_model_id {
            env.push(("HALOGEN_MODEL_ID".to_string(), value.clone()));
        }
        if let Some(value) = &config.halogen_checkpoint {
            env.push(("HALOGEN_CHECKPOINT".to_string(), value.clone()));
        }
        if config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false) {
            env.push(("HALOGEN_VISION_TOWER".to_string(), "1".to_string()));
        }
        if let Some(value) = &config.halogen_reasoning_effort {
            env.push(("HALOGEN_REASONING_EFFORT".to_string(), value.clone()));
        }
        if config.halogen_composable_context == Some(true) {
            env.push(("HALOGEN_COMPOSABLE_CONTEXT".to_string(), "1".to_string()));
            if let Some(value) = config.halogen_composable_context_floor {
                env.push((
                    "HALOGEN_COMPOSABLE_CONTEXT_FLOOR".to_string(),
                    value.to_string()
                ));
            }
            if let Some(value) = config.halogen_composable_context_bytes {
                env.push((
                    "HALOGEN_COMPOSABLE_CONTEXT_BYTES".to_string(),
                    value.to_string()
                ));
            }
        }
        if let Some(value) = &config.hf_token {
            env.push(("HF_TOKEN".to_string(), value.clone()));
        }

        Self::push_common_env(&mut env, config);

        env
    }

    /// Push every configured engine flag the environment does not hold yet.
    fn push_configured_env(env: &mut Vec<(String, String)>, config: &Config) {
        for (key, value) in crate::config::fields::engine_env(config) {
            if !env.iter().any(|(existing, _)| existing == &key) {
                env.push((key, value));
            }
        }
    }

    /// Push API key and extra env to the environment vector.
    fn push_common_env(env: &mut Vec<(String, String)>, config: &Config) {
        if let Some(key) = &config.halogen_api_key
            && !key.is_empty()
        {
            env.push(("HALOGEN_API_KEY".to_string(), key.clone()));
        }
        if let Some(extra) = &config.halogen_extra_env {
            for pair in extra.split_whitespace() {
                if let Some((k, v)) = pair.split_once('=') {
                    env.push((k.to_string(), v.to_string()));
                }
            }
        }
    }

    /// Push NPU environment variables.
    fn push_npu_env(env: &mut Vec<(String, String)>, models: &str, config: &Config) {
        env.push(("HALOGEN_NPU_MODELS".to_string(), models.to_string()));
        env.push(("HSA_OVERRIDE_GFX_VERSION".to_string(), "11.5.1".to_string()));
        if let Some(floor) = config.halogen_npu_host_floor_gib {
            env.push(("HALOGEN_NPU_HOST_FLOOR_GIB".to_string(), floor.to_string()));
        }
    }

    /// Copy NPU weights from the host NPU folder into `<models_dir>/npu`, one
    /// model at a time, whenever the model folder does not already hold a
    /// matching copy. This avoids a nested bind mount (`/models` plus
    /// `/models/npu` inside it), which runc cannot prepare when the overlay
    /// rootfs is read-only at container init.
    ///
    /// A copy that no longer matches the host (changed size or changed file
    /// set) is replaced, so refreshed weights reach the container. Each model
    /// lands through a staging path and a rename, so an interrupted copy never
    /// leaves a half-present model behind.
    ///
    /// # Arguments
    ///
    /// * `npu_dir` — the folder that holds the NPU weights on the host.
    /// * `models_dir` — the folder that holds the model weights.
    ///
    /// # Errors
    ///
    /// Returns an error when the files cannot be read or copied.
    fn copy_npu_weights_into_model_dir(npu_dir: &Path, models_dir: &Path) -> AppResult<()> {
        if !npu_dir.exists() {
            return Ok(());
        }
        let target = models_dir.join("npu");
        std::fs::create_dir_all(&target)?;
        for entry in std::fs::read_dir(npu_dir)? {
            let entry = entry?;
            let dest = target.join(entry.file_name());
            if dest.exists() && Self::npu_entry_matches(&entry.path(), &dest)? {
                continue;
            }
            if dest.exists() {
                if dest.is_dir() {
                    std::fs::remove_dir_all(&dest)?;
                } else {
                    std::fs::remove_file(&dest)?;
                }
            }
            let staging = target.join(format!(".{}-copying", entry.file_name().to_string_lossy()));
            match std::fs::symlink_metadata(&staging) {
                Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&staging)?,
                Ok(_) => std::fs::remove_file(&staging)?,
                Err(_) => {}
            }
            if entry.path().is_dir() {
                Self::copy_dir_recursive(&entry.path(), &staging)?;
            } else {
                std::fs::copy(entry.path(), &staging)?;
            }
            std::fs::rename(&staging, &dest)?;
        }
        Ok(())
    }

    /// Whether the copy at `dest` still matches the host entry at `src`:
    /// directories carry the same file set at the same sizes, files the same
    /// size. Sizes stand in for checksums — cheap, and enough to catch a
    /// refreshed or truncated weights folder.
    fn npu_entry_matches(src: &Path, dest: &Path) -> AppResult<bool> {
        if src.is_dir() != dest.is_dir() {
            return Ok(false);
        }
        if src.is_dir() {
            let mut src_files = Vec::new();
            Self::collect_file_inventory(src, Path::new(""), &mut src_files)?;
            let mut dest_files = Vec::new();
            Self::collect_file_inventory(dest, Path::new(""), &mut dest_files)?;
            src_files.sort();
            dest_files.sort();
            Ok(src_files == dest_files)
        } else {
            Ok(std::fs::metadata(src)?.len() == std::fs::metadata(dest)?.len())
        }
    }

    /// Collect the files under `root` as relative paths with their sizes.
    fn collect_file_inventory(
        root: &Path,
        prefix: &Path,
        out: &mut Vec<(PathBuf, u64)>
    ) -> AppResult<()> {
        for entry in std::fs::read_dir(root)? {
            let entry = entry?;
            let rel = prefix.join(entry.file_name());
            let path = entry.path();
            if path.is_dir() {
                Self::collect_file_inventory(&path, &rel, out)?;
            } else {
                out.push((rel, entry.metadata()?.len()));
            }
        }
        Ok(())
    }

    /// Recursively copy a directory tree.
    fn copy_dir_recursive(src: &Path, dest: &Path) -> AppResult<()> {
        std::fs::create_dir_all(dest)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let dest_child = dest.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                Self::copy_dir_recursive(&entry.path(), &dest_child)?;
            } else {
                std::fs::copy(entry.path(), &dest_child)?;
            }
        }
        Ok(())
    }

    /// Check for kv8 + composable context conflict.
    fn check_kv8_composable_conflict(env: &[(String, String)], kv8: bool) -> AppResult<()> {
        if kv8
            && env
                .iter()
                .any(|(k, v)| k == "HALOGEN_COMPOSABLE_CONTEXT" && v == "1")
        {
            return Err(AppError::InvalidArgument {
                details: "8-bit KV cache and HALOGEN_COMPOSABLE_CONTEXT=1 cannot be combined"
                    .to_string()
            });
        }
        Ok(())
    }

    /// Build the specification of the main model.
    ///
    /// # Arguments
    ///
    /// * `config` — the loaded configuration.
    /// * `kv8` — whether the 8-bit KV cache runs.
    /// * `npu_models` — the NPU models the configuration names.
    /// * `npu_device` — the NPU device the container uses.
    ///
    /// # Returns
    ///
    /// The specification of the container.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration lacks a value the container
    /// needs.
    pub fn for_main_model(
        config: &Config,
        kv8: bool,
        npu_models: Option<&str>,
        npu_device: Option<&str>
    ) -> AppResult<Self> {
        let publish = PublishArgs::from_config(config)?;
        let gpu = GpuArgs::engine_defaults();
        let models_dir = config.configured_models_dir()?;

        let mut env = Self::main_model_env(config, kv8);

        let mut devices = Vec::new();
        if let Some(models) = npu_models
            && let Some(device) = npu_device
        {
            Self::push_npu_env(&mut env, models, config);
            devices.push(device.to_string());
            let npu_dir = crate::registry::npu::npu_dir();
            Self::copy_npu_weights_into_model_dir(&npu_dir, &models_dir)?;
        }

        Self::push_configured_env(&mut env, config);

        let mut volumes = vec![VolumeSpec {
            source:   models_dir,
            target:   "/models".to_string(),
            readonly: false
        }];
        Self::push_host_path_mounts(config, &mut env, &mut volumes);

        Self::check_kv8_composable_conflict(&env, kv8)?;

        Ok(Self {
            name: MAIN_CONTAINER.to_string(),
            image: config.configured_image()?,
            gpu_args: gpu,
            publish_args: publish,
            env,
            volumes,
            devices,
            extra_args: Vec::new(),
            rm: true,
            detach: false,
            log_driver: None,
            log_path: None
        })
    }

    /// Build the specification of a registry model.
    ///
    /// # Arguments
    ///
    /// * `key` — the model the container runs.
    /// * `config` — the loaded configuration.
    ///
    /// # Returns
    ///
    /// The specification of the container.
    ///
    /// # Errors
    ///
    /// Returns an error when the folder of the weights is missing or the
    /// configuration names no image.
    pub fn for_registry_model(key: ModelKey, config: &Config) -> AppResult<Self> {
        let registry = crate::registry::models::ModelRegistry::from_key(key);
        let publish = PublishArgs::from_config(config)?;
        let gpu = GpuArgs::engine_defaults();
        let model_dir = crate::registry::model_dir(key, config);

        if !model_dir.exists() && !registry.create_dir {
            return Err(AppError::WeightsDirMissing {
                path: model_dir.display().to_string()
            });
        }

        let image = match std::env::var(registry.key.env_image_override())
            .ok()
            .or(registry.image)
        {
            Some(image) => image,
            None => config.configured_image()?
        };

        let mut env = Vec::new();

        let ctx = config.halogen_ctx.or(registry.context);
        if let Some(ctx) = ctx {
            env.push(("HALOGEN_CTX".to_string(), ctx.to_string()));
        }
        if let Some(serve) = registry.serve_model {
            env.push(("HALOGEN_SERVE_MODEL".to_string(), serve));
        }

        let catalog = crate::registry::upstream::current();
        if let Some(entry) = catalog.model(key.upstream_key())
            && let Some(checkpoint) = &entry.checkpoint
        {
            env.push((
                "HALOGEN_CHECKPOINT".to_string(),
                format!("/models/{checkpoint}")
            ));
            if config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false)
                && entry.file_by_suffix("vision.hgn").is_some()
            {
                env.push(("HALOGEN_VISION_TOWER".to_string(), "1".to_string()));
            }
        }

        Self::push_common_env(&mut env, config);

        let npu_models = crate::registry::npu::npu_models(config);
        let npu_device = if npu_models.is_some() {
            crate::registry::npu::npu_device_for_container(config)
        } else {
            None
        };

        let mut devices = Vec::new();
        if let Some(models) = npu_models.as_deref()
            && let Some(device) = npu_device.as_deref()
        {
            Self::push_npu_env(&mut env, models, config);
            devices.push(device.to_string());
            let npu_dir = crate::registry::npu::npu_dir();
            Self::copy_npu_weights_into_model_dir(&npu_dir, &model_dir)?;
        }

        Self::push_configured_env(&mut env, config);

        let mut volumes = vec![VolumeSpec {
            source:   model_dir,
            target:   "/models".to_string(),
            readonly: registry.mount_readonly
        }];
        Self::push_host_path_mounts(config, &mut env, &mut volumes);

        Ok(Self {
            name: registry.container,
            image,
            gpu_args: gpu,
            publish_args: publish,
            env,
            volumes,
            devices,
            extra_args: Vec::new(),
            rm: true,
            detach: false,
            log_driver: None,
            log_path: None
        })
    }

    /// Build the specification of the server without a big checkpoint.
    ///
    /// # Arguments
    ///
    /// * `config` — the loaded configuration.
    /// * `npu` — the NPU models the server serves, when any.
    /// * `log_path` — the file the server logs into.
    ///
    /// # Returns
    ///
    /// The specification of the container.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration lacks a value the container
    /// needs.
    pub fn for_checkpointless(
        config: &Config,
        npu: Option<&NpuMount>,
        log_path: PathBuf
    ) -> AppResult<Self> {
        let publish = PublishArgs::from_config(config)?;
        let gpu = GpuArgs::engine_defaults();

        let mut env = vec![("_hg_npu_alone".to_string(), "1".to_string())];

        Self::push_common_env(&mut env, config);

        let mut devices = Vec::new();
        let mut volumes = Vec::new();

        let models_dir = crate::registry::model_dir(ModelKey::Qwen, config);
        if let Some(mount) = npu {
            Self::push_npu_env(&mut env, &mount.ids, config);
            devices.push(mount.device.clone());
            Self::copy_npu_weights_into_model_dir(&mount.dir, &models_dir)?;
        }

        Self::push_configured_env(&mut env, config);

        if models_dir.exists() {
            volumes.push(VolumeSpec {
                source:   models_dir,
                target:   "/models".to_string(),
                readonly: true
            });
        }
        Self::push_host_path_mounts(config, &mut env, &mut volumes);

        Ok(Self {
            name: MAIN_CONTAINER.to_string(),
            image: config.configured_image()?,
            gpu_args: gpu,
            publish_args: publish,
            env,
            volumes,
            devices,
            extra_args: Vec::new(),
            rm: true,
            detach: true,
            log_driver: Some("k8s-file".to_string()),
            log_path: Some(log_path)
        })
    }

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_main_model_env_forwards_composable_context() {
        let mut config = Config {
            halogen_composable_context: Some(true),
            halogen_composable_context_floor: Some(8),
            halogen_composable_context_bytes: Some(4096),
            ..Config::default()
        };

        let env = ContainerSpec::main_model_env(&config, false);
        assert!(
            env.iter()
                .any(|(k, v)| k == "HALOGEN_COMPOSABLE_CONTEXT" && v == "1")
        );
        assert!(
            env.iter()
                .any(|(k, v)| k == "HALOGEN_COMPOSABLE_CONTEXT_FLOOR" && v == "8")
        );
        assert!(
            env.iter()
                .any(|(k, v)| k == "HALOGEN_COMPOSABLE_CONTEXT_BYTES" && v == "4096")
        );

        config.halogen_composable_context = None;
        let env = ContainerSpec::main_model_env(&config, false);
        assert!(!env.iter().any(|(k, _)| k == "HALOGEN_COMPOSABLE_CONTEXT"));
    }

    #[test]
    fn configured_flags_join_the_env_without_overwriting_the_specials() {
        let config = Config {
            halogen_max_tok: Some(16384),
            halogen_ctx: Some(131_072),
            ..Config::default()
        };
        let mut env = vec![("HALOGEN_CTX".to_string(), "262144".to_string())];

        ContainerSpec::push_configured_env(&mut env, &config);

        assert!(
            env.iter()
                .any(|(k, v)| k == "HALOGEN_MAX_TOK" && v == "16384")
        );
        let ctx: Vec<&(String, String)> = env.iter().filter(|(k, _)| k == "HALOGEN_CTX").collect();
        assert_eq!(ctx.len(), 1, "the special push wins over the generic pass");
        assert_eq!(ctx[0].1, "262144");
    }

    #[test]
    fn the_configured_context_wins_over_the_model_default() {
        let config = Config {
            halogen_ctx: Some(131_072),
            ..Config::default()
        };

        let spec = ContainerSpec::for_registry_model(ModelKey::Flint, &config).unwrap();

        assert!(
            spec.env
                .iter()
                .any(|(k, v)| k == "HALOGEN_CTX" && v == "131072")
        );
        assert!(
            !spec
                .env
                .iter()
                .any(|(k, v)| k == "HALOGEN_CTX" && v != "131072")
        );
    }

    #[test]
    fn a_registry_model_env_carries_the_configured_flags() {
        let config = Config {
            halogen_max_tok: Some(16384),
            halogen_api_port: Some(9000),
            ..Config::default()
        };

        let spec = ContainerSpec::for_registry_model(ModelKey::Flint, &config).unwrap();

        assert!(
            spec.env
                .iter()
                .any(|(k, v)| k == "HALOGEN_MAX_TOK" && v == "16384")
        );
        assert_eq!(spec.publish_args.container_port, 9000);
    }

    #[test]
    fn test_copy_npu_weights_adds_missing_models_only() {
        let root = tempfile::TempDir::new().unwrap();
        let npu_dir = root.path().join("npu-host");
        let models_dir = root.path().join("models");
        std::fs::create_dir_all(npu_dir.join("model-a")).unwrap();
        std::fs::write(npu_dir.join("model-a/weights.hgn"), b"fresh-a").unwrap();
        std::fs::create_dir_all(npu_dir.join("model-b")).unwrap();
        std::fs::write(npu_dir.join("model-b/weights.hgn"), b"fresh-b").unwrap();
        std::fs::create_dir_all(models_dir.join("npu/model-a")).unwrap();
        std::fs::write(models_dir.join("npu/model-a/weights.hgn"), b"fresh-a").unwrap();

        ContainerSpec::copy_npu_weights_into_model_dir(&npu_dir, &models_dir).unwrap();

        assert_eq!(
            std::fs::read(models_dir.join("npu/model-a/weights.hgn")).unwrap(),
            b"fresh-a"
        );
        assert_eq!(
            std::fs::read(models_dir.join("npu/model-b/weights.hgn")).unwrap(),
            b"fresh-b"
        );
        let mut names: Vec<String> = std::fs::read_dir(models_dir.join("npu"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names, vec!["model-a".to_string(), "model-b".to_string()]);
    }

    #[test]
    fn test_copy_npu_weights_refreshes_changed_model() {
        let root = tempfile::TempDir::new().unwrap();
        let npu_dir = root.path().join("npu-host");
        let models_dir = root.path().join("models");
        std::fs::create_dir_all(npu_dir.join("model-a")).unwrap();
        std::fs::write(npu_dir.join("model-a/weights.hgn"), b"new-a-longer").unwrap();
        std::fs::create_dir_all(models_dir.join("npu/model-a")).unwrap();
        std::fs::write(models_dir.join("npu/model-a/weights.hgn"), b"old-a").unwrap();
        std::fs::write(models_dir.join("npu/model-a/dropped.hgn"), b"gone").unwrap();

        ContainerSpec::copy_npu_weights_into_model_dir(&npu_dir, &models_dir).unwrap();

        assert_eq!(
            std::fs::read(models_dir.join("npu/model-a/weights.hgn")).unwrap(),
            b"new-a-longer"
        );
        assert!(!models_dir.join("npu/model-a/dropped.hgn").exists());
    }

    #[test]
    fn test_copy_npu_weights_copies_a_bare_file_as_a_file() {
        let root = tempfile::TempDir::new().unwrap();
        let npu_dir = root.path().join("npu-host");
        let models_dir = root.path().join("models");
        std::fs::create_dir_all(&npu_dir).unwrap();
        std::fs::write(npu_dir.join("notes.txt"), b"note").unwrap();

        ContainerSpec::copy_npu_weights_into_model_dir(&npu_dir, &models_dir).unwrap();

        let dest = models_dir.join("npu/notes.txt");
        assert!(dest.is_file());
        assert_eq!(std::fs::read(&dest).unwrap(), b"note");
    }

    #[test]
    fn test_copy_npu_weights_cleans_stale_staging() {
        let root = tempfile::TempDir::new().unwrap();
        let npu_dir = root.path().join("npu-host");
        let models_dir = root.path().join("models");
        std::fs::create_dir_all(npu_dir.join("model-a")).unwrap();
        std::fs::write(npu_dir.join("model-a/weights.hgn"), b"fresh-a").unwrap();
        let target = models_dir.join("npu");
        std::fs::create_dir_all(target.join(".model-a-copying")).unwrap();

        ContainerSpec::copy_npu_weights_into_model_dir(&npu_dir, &models_dir).unwrap();

        assert!(target.join("model-a/weights.hgn").exists());
        assert!(!target.join(".model-a-copying").exists());
    }
}

#[cfg(test)]
mod cache_mount_tests {
    use super::*;

    #[test]
    fn a_configured_cache_dir_mounts_into_the_container() {
        let dir = std::env::temp_dir().join(format!("xenon-cache-mount-{}", std::process::id()));
        let config = Config {
            halogen_cache_dir: Some(dir.display().to_string()),
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            models_dir: Some(std::path::PathBuf::from("/tmp/xenon-spec-models")),
            ..Config::default()
        };

        let spec =
            ContainerSpec::for_main_model(&config, false, None, None).expect("the spec builds");
        let cmd = spec.to_command().join(" ");

        assert!(cmd.contains("-e HALOGEN_CACHE_DIR=/cache"));
        assert!(cmd.contains(":/cache"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_configured_record_dir_and_template_mount_too() {
        let dir = std::env::temp_dir().join(format!("xenon-records-{}", std::process::id()));
        let template = dir.join("t.jinja");
        std::fs::create_dir_all(&dir).expect("records dir");
        std::fs::write(&template, "template").expect("template file");
        let config = Config {
            halogen_record_dir: Some(dir.display().to_string()),
            halogen_chat_template: Some(template.display().to_string()),
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            models_dir: Some(std::path::PathBuf::from("/tmp/xenon-spec-models")),
            ..Config::default()
        };

        let spec =
            ContainerSpec::for_main_model(&config, false, None, None).expect("the spec builds");
        let cmd = spec.to_command().join(" ");

        assert!(cmd.contains("-e HALOGEN_RECORD_DIR=/records"));
        assert!(cmd.contains(":/records"));
        assert!(cmd.contains("-e HALOGEN_CHAT_TEMPLATE=/templates/chat-template.jinja"));
        assert!(cmd.contains("/templates/chat-template.jinja:ro"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_chat_template_that_is_not_a_file_mounts_nothing() {
        let config = Config {
            halogen_chat_template: Some("/no/such/template.jinja".to_string()),
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            models_dir: Some(std::path::PathBuf::from("/tmp/xenon-spec-models")),
            ..Config::default()
        };

        let spec =
            ContainerSpec::for_main_model(&config, false, None, None).expect("the spec builds");
        let cmd = spec.to_command().join(" ");

        assert!(!cmd.contains("HALOGEN_CHAT_TEMPLATE"));
    }

    #[test]
    fn a_df2_file_rides_the_generic_pass() {
        let config = Config {
            halogen_df2_file: Some("/models/qwen4-35b-a3b-dflash2-mixed.hgn".to_string()),
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            models_dir: Some(std::path::PathBuf::from("/tmp/xenon-spec-models")),
            ..Config::default()
        };

        let spec =
            ContainerSpec::for_main_model(&config, false, None, None).expect("the spec builds");
        let cmd = spec.to_command().join(" ");

        assert!(cmd.contains("-e HALOGEN_DF2_FILE=/models/qwen4-35b-a3b-dflash2-mixed.hgn"));
    }

    #[test]
    fn an_empty_cache_dir_mounts_nothing() {
        let config = Config {
            halogen_cache_dir: Some(String::new()),
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            models_dir: Some(std::path::PathBuf::from("/tmp/xenon-spec-models")),
            ..Config::default()
        };

        let spec =
            ContainerSpec::for_main_model(&config, false, None, None).expect("the spec builds");
        let cmd = spec.to_command().join(" ");

        assert!(!cmd.contains("HALOGEN_CACHE_DIR"));
        assert!(!cmd.contains(":/cache"));
    }
}
