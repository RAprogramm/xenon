// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The builders of the specification: the entry points that assemble it
//! for each model.

use std::{
    env::var,
    path::{Path, PathBuf}
};

use super::{
    super::{
        args::{GpuArgs, PublishArgs},
        secrets::{ApiKeyDelivery, SecretMount, api_key_delivery}
    },
    env::{
        main_model_env, npu_side, push_common_env, push_configured_env, push_model_checkpoint_env,
        push_npu_env
    },
    mounts::{push_host_path_mounts, push_mounts, push_npu_mount},
    shapes::{ContainerSpec, NpuMount, VolumeSpec}
};
use crate::{
    config::Config,
    error::{AppError, AppResult},
    registry::{
        MAIN_CONTAINER, held_context, model_dir,
        models::ModelKey,
        npu::{npu_device_for_container, npu_models},
        upstream::current
    },
    weights::{PACKAGE_MOUNT, configured_model_id, loom_package_dir}
};

impl ContainerSpec {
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
        push_common_env(env, config);
        let models = npu_models(config);
        let device = if models.is_some() {
            npu_device_for_container(config)
        } else {
            None
        };
        let (devices, npu_dir) = npu_side(env, models.as_deref(), device.as_deref(), config);
        push_configured_env(env, config);
        push_mounts(volumes, models_dir, models_readonly, npu_dir.as_deref());
        push_host_path_mounts(config, env, volumes);
        devices
    }

    /// Assemble the specification every container run shares.
    ///
    /// The engine defaults and the fixed parts of the run are set here; the
    /// callers supply the name, the image, the publish args, the
    /// environment, the volumes, the secrets, and the devices.
    fn assemble(
        name: String,
        image: String,
        publish: PublishArgs,
        env: Vec<(String, String)>,
        volumes: Vec<VolumeSpec>,
        secrets: Vec<SecretMount>,
        devices: Vec<String>
    ) -> Self {
        Self {
            name,
            image,
            gpu_args: GpuArgs::engine_defaults(),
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
        }
    }

    /// Build the specification of the main model.
    ///
    /// When the checkpoint names a Loom program package — a folder holding
    /// `model.json` — the package specification takes over: the folder
    /// mounts read-only and the checkpoint names that folder.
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
        if let Some(package) = loom_package_dir(config) {
            return Self::for_loom_package(config, &package, npu_models, npu_device);
        }
        let publish = PublishArgs::from_config(config)?;
        let models_dir = config.configured_models_dir()?;
        let mut env = main_model_env(config, kv8);
        let (devices, npu_dir) = npu_side(&mut env, npu_models, npu_device, config);
        push_configured_env(&mut env, config);
        let mut volumes = Vec::new();
        push_mounts(&mut volumes, models_dir, false, npu_dir.as_deref());
        push_host_path_mounts(config, &mut env, &mut volumes);
        Self::check_kv8_composable_conflict(&env, kv8)?;
        let mut secrets = Vec::new();
        Self::apply_api_key_delivery(config, &mut env, &mut volumes, &mut secrets)?;
        Ok(Self::assemble(
            MAIN_CONTAINER.to_string(),
            config.configured_image()?,
            publish,
            env,
            volumes,
            secrets,
            devices
        ))
    }

    /// Build the specification that serves a Loom program package.
    ///
    /// The package folder mounts read-only where the server runs the
    /// program from, and the checkpoint names that folder. The package
    /// brings its own weights, context length, and tokenizer: nothing is
    /// downloaded, converted, or measured for it, so the environment
    /// carries only what bounds the program itself — the folder it runs
    /// from, the id it answers as, and the settings the user shaped: the
    /// context length, the requests served at once, the NPU sidecars, the
    /// host paths, and the API key.
    ///
    /// # Arguments
    ///
    /// * `config` — the loaded configuration.
    /// * `package` — the Loom program package folder on the host.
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
    fn for_loom_package(
        config: &Config,
        package: &Path,
        npu_models: Option<&str>,
        npu_device: Option<&str>
    ) -> AppResult<Self> {
        let publish = PublishArgs::from_config(config)?;
        let mut env = vec![("HALOGEN_CHECKPOINT".to_string(), PACKAGE_MOUNT.to_string())];
        if let Some(id) = configured_model_id(config) {
            env.push(("HALOGEN_MODEL_ID".to_string(), id.to_string()));
        }
        if let Some(ctx) = config.halogen_ctx {
            env.push(("HALOGEN_CTX".to_string(), ctx.to_string()));
        }
        if let Some(slots) = config.halogen_kv_slots {
            env.push(("HALOGEN_KV_SLOTS".to_string(), slots.to_string()));
        }
        let (devices, npu_dir) = npu_side(&mut env, npu_models, npu_device, config);
        push_configured_env(&mut env, config);
        push_common_env(&mut env, config);
        let mut volumes = vec![VolumeSpec {
            source:   package.to_path_buf(),
            target:   PACKAGE_MOUNT.to_string(),
            readonly: true
        }];
        if let Some(dir) = npu_dir.as_deref() {
            push_npu_mount(&mut volumes, dir);
        }
        push_host_path_mounts(config, &mut env, &mut volumes);
        let mut secrets = Vec::new();
        Self::apply_api_key_delivery(config, &mut env, &mut volumes, &mut secrets)?;
        Ok(Self::assemble(
            MAIN_CONTAINER.to_string(),
            config.configured_image()?,
            publish,
            env,
            volumes,
            secrets,
            devices
        ))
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
        let model_dir = model_dir(key, config);
        if !model_dir.exists() && !registry.create_dir {
            return Err(AppError::WeightsDirMissing {
                path: model_dir.display().to_string()
            });
        }
        let ctx = config
            .halogen_ctx
            .or_else(|| held_context(&registry, config));
        let image = match var(registry.key.env_image_override())
            .ok()
            .or(registry.image)
        {
            Some(image) => image,
            None => config.configured_image()?
        };
        let mut env = Vec::new();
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
            push_model_checkpoint_env(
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
        Ok(Self::assemble(
            registry.container,
            image,
            publish,
            env,
            volumes,
            secrets,
            devices
        ))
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
            push_model_checkpoint_env(&mut env, checkpoint, has_vision_file, config);
        }
        let mut volumes = Vec::new();
        let devices =
            Self::assemble_model_env_and_mounts(&mut env, &mut volumes, model_dir, false, config);
        let mut secrets = Vec::new();
        Self::apply_api_key_delivery(config, &mut env, &mut volumes, &mut secrets)?;
        Ok(Self::assemble(
            MAIN_CONTAINER.to_string(),
            image,
            publish,
            env,
            volumes,
            secrets,
            devices
        ))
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
        let mut env = vec![("_hg_npu_alone".to_string(), "1".to_string())];
        push_common_env(&mut env, config);
        let mut devices = Vec::new();
        let mut volumes = Vec::new();
        let models_dir = model_dir(ModelKey::Qwen, config);
        let npu_dir = npu.map(|mount| {
            push_npu_env(&mut env, &mount.ids, config);
            devices.push(mount.device.clone());
            mount.dir.clone()
        });
        let npu_dir = npu_dir.filter(|dir| dir.is_dir());
        push_configured_env(&mut env, config);
        if models_dir.exists() {
            volumes.push(VolumeSpec {
                source:   models_dir,
                target:   "/models".to_string(),
                readonly: true
            });
        }
        if let Some(dir) = npu_dir {
            push_npu_mount(&mut volumes, &dir);
        }
        push_host_path_mounts(config, &mut env, &mut volumes);
        let mut secrets = Vec::new();
        Self::apply_api_key_delivery(config, &mut env, &mut volumes, &mut secrets)?;
        let mut spec = Self::assemble(
            MAIN_CONTAINER.to_string(),
            config.configured_image()?,
            publish,
            env,
            volumes,
            secrets,
            devices
        );
        spec.detach = true;
        spec.log_driver = Some("k8s-file".to_string());
        spec.log_path = Some(log_path);
        Ok(spec)
    }
}
