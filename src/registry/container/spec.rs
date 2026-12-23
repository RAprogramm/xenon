// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The container specification podman starts from.

use std::{
    env::var,
    fs::create_dir_all,
    path::{Path, PathBuf}
};

use super::{
    args::{GpuArgs, PublishArgs},
    mountpoints::prepare_mountpoints,
    secrets::{ApiKeyDelivery, SecretMount, api_key_delivery, store_api_key_secret}
};
use crate::{
    cli::output::warn,
    config::{Config, fields::engine_env},
    error::{AppError, AppResult},
    registry::{
        MAIN_CONTAINER, model_dir,
        models::ModelKey,
        npu::{npu_device_for_container, npu_dir, npu_models},
        upstream::current
    }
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
    pub secrets:      Vec<SecretMount>,
    pub extra_args:   Vec<String>,
    pub rm:           bool,
    pub detach:       bool,
    pub log_driver:   Option<String>,
    pub log_path:     Option<PathBuf>
}

/// The value as a trimmed string, when it carries anything.
pub(super) fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// Split a `KEY=value` list into pairs, quotes keeping spaces inside a value.
///
/// A pair without `=` is skipped: the setting would not reach the engine as
/// an environment entry anyway. Quotes around a key are read as part of the
/// key only when they wrap the whole name.
///
/// # Arguments
///
/// * `extra` — the raw `HALOGEN_EXTRA_ENV` setting.
///
/// # Returns
///
/// The pairs in the order the setting names them.
///
/// # Examples
///
/// ```
/// use xenon::registry::container::parse_extra_env;
///
/// let pairs = parse_extra_env("A=1 B=\"two words\" C='x=y'");
/// assert_eq!(pairs.len(), 3);
/// assert_eq!(pairs[1], ("B".to_string(), "two words".to_string()));
/// ```
#[must_use]
pub fn parse_extra_env(extra: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut rest = extra;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return pairs;
        }
        let mut token = String::new();
        let mut quote = None;
        let mut ended_on_space = false;
        for (index, character) in rest.char_indices() {
            if let Some(mark) = quote {
                if character == mark {
                    quote = None;
                    continue;
                }
                token.push(character);
            } else if character == '"' || character == '\'' {
                quote = Some(character);
            } else if character.is_whitespace() {
                rest = &rest[index..];
                ended_on_space = true;
                break;
            } else {
                token.push(character);
            }
        }
        if let Some((key, value)) = token.split_once('=') {
            pairs.push((key.to_string(), value.to_string()));
        }
        if !ended_on_space {
            return pairs;
        }
    }
}

/// One host path bound into the container.
#[derive(Debug, Clone)]
pub struct VolumeSpec {
    /// The path on the host.
    pub source:   PathBuf,
    /// The path the mount takes inside the container.
    pub target:   String,
    /// Whether the container may write through the mount.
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
        let push_dir = |env: &mut Vec<(String, String)>,
                        volumes: &mut Vec<VolumeSpec>,
                        key: &str,
                        host: &str,
                        target: &str,
                        env_key: &str| {
            let host = std::path::PathBuf::from(host);
            if let Err(error) = create_dir_all(&host) {
                warn(&format!("the directory for {key} stays unused: {error}"));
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
                warn(&format!(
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
        for (key, value) in engine_env(config) {
            if !env.iter().any(|(existing, _)| existing == &key) {
                env.push((key, value));
            }
        }
    }

    /// Push the extra env to the environment vector.
    ///
    /// The API key never travels here: it reaches the container as a podman
    /// secret or a bound key file, never as an environment value that `ps`
    /// and `podman inspect` would show.
    fn push_common_env(env: &mut Vec<(String, String)>, config: &Config) {
        if let Some(extra) = &config.halogen_extra_env {
            for (key, value) in parse_extra_env(extra) {
                env.push((key, value));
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

    /// Push the checkpoint and vision-tower environment of a model.
    ///
    /// The checkpoint the server loads mounts under `/models`. The vision
    /// tower turns on only when the model carries a `vision.hgn` file and
    /// the configuration asks for it.
    fn push_model_checkpoint_env(
        env: &mut Vec<(String, String)>,
        checkpoint: &str,
        has_vision_file: bool,
        config: &Config
    ) {
        env.push((
            "HALOGEN_CHECKPOINT".to_string(),
            format!("/models/{checkpoint}")
        ));
        if config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false)
            && has_vision_file
        {
            env.push(("HALOGEN_VISION_TOWER".to_string(), "1".to_string()));
        }
    }

    /// The NPU side of a spec: the env the sidecars need, the device
    /// nodes they run on, and the folder that holds their weights when
    /// the machine has one.
    fn npu_side(
        env: &mut Vec<(String, String)>,
        npu_models: Option<&str>,
        npu_device: Option<&str>,
        config: &Config
    ) -> (Vec<String>, Option<std::path::PathBuf>) {
        let mut devices = Vec::new();
        let npu_dir = match (npu_models, npu_device) {
            (Some(models), Some(device)) => {
                Self::push_npu_env(env, models, config);
                devices.push(device.to_string());
                Some(npu_dir()).filter(|dir| dir.is_dir())
            }
            _ => None
        };
        (devices, npu_dir)
    }

    /// Mount the folder that holds the NPU weights where the engine reads
    /// them: `/models/npu`.
    ///
    /// The engine resolves a bare NPU name to `/models/npu/<name>/`, while the
    /// host keeps its NPU weights beside the checkpoint folder rather than
    /// inside it. A mount of its own joins the two, so the weights stay one
    /// copy on disk and a start carries no bytes. The engine converts a
    /// Hugging Face checkpoint in place and keeps the compiled graphs beside
    /// it, so the mount stays writable even where `/models` itself is not.
    ///
    /// # Arguments
    ///
    /// * `volumes` — the mounts of the container, `/models` already among them.
    /// * `npu_dir` — the folder that holds the NPU weights on the host.
    fn push_npu_mount(volumes: &mut Vec<VolumeSpec>, npu_dir: &Path) {
        volumes.push(VolumeSpec {
            source:   npu_dir.to_path_buf(),
            target:   "/models/npu".to_string(),
            readonly: false
        });
    }

    /// Mount the models folder and the NPU weights where the engine reads
    /// them.
    ///
    /// The models folder mounts at `/models`; the NPU folder joins it at
    /// `/models/npu` so a start carries no bytes.
    fn push_mounts(
        volumes: &mut Vec<VolumeSpec>,
        models_dir: PathBuf,
        models_readonly: bool,
        npu_dir: Option<&Path>
    ) {
        volumes.push(VolumeSpec {
            source:   models_dir,
            target:   "/models".to_string(),
            readonly: models_readonly
        });
        if let Some(dir) = npu_dir {
            Self::push_npu_mount(volumes, dir);
        }
    }

    /// Assemble the runtime the model container runs with: the common env,
    /// the NPU side, the configured engine flags, and the mounts.
    ///
    /// # Returns
    ///
    /// The device nodes the container runs on.
    fn assemble_model_env_and_mounts(
        env: &mut Vec<(String, String)>,
        volumes: &mut Vec<VolumeSpec>,
        models_dir: PathBuf,
        models_readonly: bool,
        config: &Config
    ) -> Vec<String> {
        Self::push_common_env(env, config);
        let models = npu_models(config);
        let device = if models.is_some() {
            npu_device_for_container(config)
        } else {
            None
        };
        let (devices, npu_dir) = Self::npu_side(env, models.as_deref(), device.as_deref(), config);
        Self::push_configured_env(env, config);
        Self::push_mounts(volumes, models_dir, models_readonly, npu_dir.as_deref());
        Self::push_host_path_mounts(config, env, volumes);
        devices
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
        let (devices, npu_dir) = Self::npu_side(&mut env, npu_models, npu_device, config);
        Self::push_configured_env(&mut env, config);
        let mut volumes = Vec::new();
        Self::push_mounts(&mut volumes, models_dir, false, npu_dir.as_deref());
        Self::push_host_path_mounts(config, &mut env, &mut volumes);
        Self::check_kv8_composable_conflict(&env, kv8)?;
        Self::assemble(config, gpu, publish, env, volumes, devices, false)
    }

    /// Assemble the specification every container run shares.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration lacks the image.
    /// Add the API key delivery to the environment, the volumes, the secrets.
    ///
    /// # Errors
    ///
    /// Returns an error when the configured key file is missing.
    fn apply_api_key_delivery(
        config: &Config,
        env: &mut Vec<(String, String)>,
        volumes: &mut Vec<VolumeSpec>,
        secrets: &mut Vec<SecretMount>
    ) -> AppResult<()> {
        match api_key_delivery(config)? {
            None => {}
            Some(ApiKeyDelivery::Secret(mount)) => {
                env.push(("HALOGEN_API_KEY_FILE".to_string(), mount.target.clone()));
                secrets.push(mount);
            }
            Some(ApiKeyDelivery::HostFile {
                host,
                target
            }) => {
                env.push(("HALOGEN_API_KEY_FILE".to_string(), target.clone()));
                volumes.push(VolumeSpec {
                    source: host,
                    target,
                    readonly: true
                });
            }
        }
        Ok(())
    }

    /// Assemble the specification every container run shares.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration lacks the image.
    fn assemble(
        config: &Config,
        gpu: GpuArgs,
        publish: PublishArgs,
        mut env: Vec<(String, String)>,
        mut volumes: Vec<VolumeSpec>,
        devices: Vec<String>,
        detach: bool
    ) -> AppResult<Self> {
        let mut secrets = Vec::new();
        Self::apply_api_key_delivery(config, &mut env, &mut volumes, &mut secrets)?;
        Ok(Self {
            name: MAIN_CONTAINER.to_string(),
            image: config.configured_image()?,
            gpu_args: gpu,
            publish_args: publish,
            env,
            volumes,
            devices,
            secrets,
            extra_args: Vec::new(),
            rm: true,
            detach,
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
        let model_dir = model_dir(key, config);
        if !model_dir.exists() && !registry.create_dir {
            return Err(AppError::WeightsDirMissing {
                path: model_dir.display().to_string()
            });
        }
        let image = match var(registry.key.env_image_override())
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
        let catalog = current();
        if let Some(entry) = catalog.model(key.upstream_key())
            && let Some(checkpoint) = &entry.checkpoint
        {
            Self::push_model_checkpoint_env(
                &mut env,
                checkpoint,
                entry.file_by_suffix("vision.hgn").is_some(),
                config
            );
        }
        let mut volumes = Vec::new();
        let devices = Self::assemble_model_env_and_mounts(
            &mut env,
            &mut volumes,
            model_dir,
            registry.mount_readonly,
            config
        );
        let mut secrets = Vec::new();
        Self::apply_api_key_delivery(config, &mut env, &mut volumes, &mut secrets)?;
        Ok(Self {
            name: registry.container,
            image,
            gpu_args: gpu,
            publish_args: publish,
            env,
            volumes,
            devices,
            secrets,
            extra_args: Vec::new(),
            rm: true,
            detach: false,
            log_driver: None,
            log_path: None
        })
    }

    /// Build the specification of an added model.
    ///
    /// The added model's weights folder mounts where the engine reads models
    /// and the checkpoint its catalog entry names is the one the server
    /// loads. The mount stays writable: the engine converts a checkpoint in
    /// place and keeps the compiled graphs beside it.
    ///
    /// # Arguments
    ///
    /// * `entry` — the added model the container runs.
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
    pub fn for_local_model(
        entry: &crate::registry::LocalModel,
        config: &Config
    ) -> AppResult<Self> {
        let publish = PublishArgs::from_config(config)?;
        let gpu = GpuArgs::engine_defaults();
        let model_dir = entry.dir(config);
        if !model_dir.exists() {
            return Err(AppError::WeightsDirMissing {
                path: model_dir.display().to_string()
            });
        }
        let image = config.configured_image()?;
        let mut env = Vec::new();
        if let Some(ctx) = config.halogen_ctx {
            env.push(("HALOGEN_CTX".to_string(), ctx.to_string()));
        }
        if let Some(checkpoint) = &entry.model.checkpoint {
            let has_vision_file = entry
                .model
                .files
                .iter()
                .any(|file| file.path.ends_with("vision.hgn"));
            Self::push_model_checkpoint_env(&mut env, checkpoint, has_vision_file, config);
        }
        let mut volumes = Vec::new();
        let devices =
            Self::assemble_model_env_and_mounts(&mut env, &mut volumes, model_dir, false, config);
        let mut secrets = Vec::new();
        Self::apply_api_key_delivery(config, &mut env, &mut volumes, &mut secrets)?;
        Ok(Self {
            name: MAIN_CONTAINER.to_string(),
            image,
            gpu_args: gpu,
            publish_args: publish,
            env,
            volumes,
            devices,
            secrets,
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
        let models_dir = model_dir(ModelKey::Qwen, config);
        let npu_dir = npu.map(|mount| {
            Self::push_npu_env(&mut env, &mount.ids, config);
            devices.push(mount.device.clone());
            mount.dir.clone()
        });
        let npu_dir = npu_dir.filter(|dir| dir.is_dir());
        Self::push_configured_env(&mut env, config);
        if models_dir.exists() {
            volumes.push(VolumeSpec {
                source:   models_dir,
                target:   "/models".to_string(),
                readonly: true
            });
        }
        if let Some(dir) = npu_dir {
            Self::push_npu_mount(&mut volumes, &dir);
        }
        Self::push_host_path_mounts(config, &mut env, &mut volumes);
        let mut spec = Self::assemble(config, gpu, publish, env, volumes, devices, true)?;
        spec.log_driver = Some("k8s-file".to_string());
        spec.log_path = Some(log_path);
        Ok(spec)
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

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use super::*;

    /// Whether the spec carries the environment pair.
    fn carries(spec: &ContainerSpec, key: &str, value: &str) -> bool {
        spec.env.iter().any(|(k, v)| k == key && v == value)
    }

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
        assert!(carries(&spec, "HALOGEN_CTX", "131072"));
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
        assert!(carries(&spec, "HALOGEN_MAX_TOK", "16384"));
        assert_eq!(spec.publish_args.container_port, 9000);
    }

    #[test]
    fn extra_env_keeps_spaces_inside_quoted_values() {
        let pairs = parse_extra_env("A=1 B=\"two words\" C='x=y'");
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[0], ("A".to_string(), "1".to_string()));
        assert_eq!(pairs[1], ("B".to_string(), "two words".to_string()));
        assert_eq!(pairs[2], ("C".to_string(), "x=y".to_string()));
    }

    #[test]
    fn extra_env_skips_pairs_without_a_value_sign() {
        let pairs = parse_extra_env("BROKEN D= E=\" \"");
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0], ("D".to_string(), String::new()));
        assert_eq!(pairs[1], ("E".to_string(), " ".to_string()));
    }

    #[test]
    fn the_npu_weights_are_mounted_where_the_engine_reads_them() {
        let root = tempfile::TempDir::new().unwrap();
        let npu_dir = root.path().join("npu-host");
        let models_dir = root.path().join("models");
        create_dir_all(npu_dir.join("model-a")).unwrap();
        write(npu_dir.join("model-a/weights.hgn"), b"fresh-a").unwrap();
        create_dir_all(&models_dir).unwrap();
        let mut volumes = vec![VolumeSpec {
            source:   models_dir.clone(),
            target:   "/models".to_string(),
            readonly: false
        }];
        ContainerSpec::push_npu_mount(&mut volumes, &npu_dir);
        assert_eq!(volumes.len(), 2);
        assert_eq!(volumes[1].source, npu_dir);
        assert_eq!(volumes[1].target, "/models/npu");
        assert!(
            !volumes[1].readonly,
            "the engine converts a checkpoint in place"
        );
        assert!(
            !models_dir.join("npu").exists(),
            "building a specification carries no bytes into the model folder"
        );
    }
}

#[cfg(test)]
mod cache_mount_tests {
    use std::fs::write;

    use super::*;

    /// A configuration the mount tests build on: the recommended image
    /// and a models folder that never needs to exist.
    fn mount_config() -> Config {
        Config {
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            models_dir: Some(std::path::PathBuf::from("/tmp/xenon-spec-models")),
            ..Config::default()
        }
    }

    /// The podman command line the mount tests assert against.
    fn main_cmd(config: &Config) -> String {
        ContainerSpec::for_main_model(config, false, None, None)
            .expect("the spec builds")
            .to_command()
            .join(" ")
    }

    #[test]
    fn a_configured_cache_dir_mounts_into_the_container() {
        let dir = tempfile::TempDir::new().expect("cache dir");
        let mut config = mount_config();
        config.halogen_cache_dir = Some(dir.path().display().to_string());
        let cmd = main_cmd(&config);
        assert!(cmd.contains("-e HALOGEN_CACHE_DIR=/cache"));
        assert!(cmd.contains(":/cache"));
    }

    #[test]
    fn a_configured_record_dir_and_template_mount_too() {
        let dir = tempfile::TempDir::new().expect("records dir");
        let template = dir.path().join("t.jinja");
        write(&template, "template").expect("template file");
        let mut config = mount_config();
        config.halogen_record_dir = Some(dir.path().display().to_string());
        config.halogen_chat_template = Some(template.display().to_string());
        let cmd = main_cmd(&config);
        assert!(cmd.contains("-e HALOGEN_RECORD_DIR=/records"));
        assert!(cmd.contains(":/records"));
        assert!(cmd.contains("-e HALOGEN_CHAT_TEMPLATE=/templates/chat-template.jinja"));
        assert!(cmd.contains("/templates/chat-template.jinja:ro"));
    }

    #[test]
    fn a_chat_template_that_is_not_a_file_mounts_nothing() {
        let mut config = mount_config();
        config.halogen_chat_template = Some("/no/such/template.jinja".to_string());
        let cmd = main_cmd(&config);
        assert!(!cmd.contains("HALOGEN_CHAT_TEMPLATE"));
    }

    #[test]
    fn a_df2_file_rides_the_generic_pass() {
        let mut config = mount_config();
        config.halogen_df2_file = Some("/models/qwen4-35b-a3b-dflash2-mixed.hgn".to_string());
        let cmd = main_cmd(&config);
        assert!(cmd.contains("-e HALOGEN_DF2_FILE=/models/qwen4-35b-a3b-dflash2-mixed.hgn"));
    }

    #[test]
    fn an_empty_cache_dir_mounts_nothing() {
        let mut config = mount_config();
        config.halogen_cache_dir = Some(String::new());
        let cmd = main_cmd(&config);
        assert!(!cmd.contains("HALOGEN_CACHE_DIR"));
        assert!(!cmd.contains(":/cache"));
    }
}

#[cfg(test)]
mod api_key_delivery_tests {
    use std::fs::write;

    use super::*;
    use crate::registry::container::{API_KEY_SECRET, API_KEY_TARGET};

    /// Whether the spec carries the environment pair.
    fn carries(spec: &ContainerSpec, key: &str, value: &str) -> bool {
        spec.env.iter().any(|(k, v)| k == key && v == value)
    }

    /// A configuration with the recommended image and a key.
    fn keyed_config() -> Config {
        Config {
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            halogen_api_key: Some("hl-test".to_string()),
            ..Config::default()
        }
    }

    #[test]
    fn the_api_key_travels_as_a_secret_not_an_env_value() {
        let spec = ContainerSpec::for_checkpointless(
            &keyed_config(),
            None,
            PathBuf::from("/tmp/xenon-key-test.log")
        )
        .unwrap();
        assert!(
            !spec.env.iter().any(|(k, _)| k == "HALOGEN_API_KEY"),
            "the key never sits in the container env"
        );
        assert!(carries(&spec, "HALOGEN_API_KEY_FILE", API_KEY_TARGET));
        assert_eq!(spec.secrets.len(), 1);
        assert_eq!(spec.secrets[0].name, API_KEY_SECRET);
        let cmd = spec.to_command().join(" ");
        assert!(cmd.contains("--secret xenon-halogen-api-key,type=mount"));
        assert!(!cmd.contains("HALOGEN_API_KEY=hl-test"));
    }

    #[test]
    fn a_configured_key_file_is_bound_instead_of_a_secret() {
        let file = tempfile::TempDir::new().unwrap();
        let host = file.path().join("key");
        write(&host, b"hl-test").unwrap();
        let config = Config {
            halogen_api_key_file: Some(host.display().to_string()),
            ..keyed_config()
        };
        let spec = ContainerSpec::for_checkpointless(
            &config,
            None,
            PathBuf::from("/tmp/xenon-key-file-test.log")
        )
        .unwrap();
        assert_eq!(spec.secrets, Vec::new());
        assert!(carries(&spec, "HALOGEN_API_KEY_FILE", API_KEY_TARGET));
        assert!(
            spec.volumes
                .iter()
                .any(|vol| vol.source == host && vol.readonly)
        );
    }

    #[test]
    fn the_model_env_carries_no_key_either() {
        let env = ContainerSpec::main_model_env(&keyed_config(), false);
        assert!(!env.iter().any(|(k, _)| k == "HALOGEN_API_KEY"));
    }
}
