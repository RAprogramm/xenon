// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The host-path mounts: the paths the configuration binds into the
//! container.

use std::{
    fs::create_dir_all,
    path::{Path, PathBuf}
};

use super::{env::non_empty, shapes::VolumeSpec};
use crate::{cli::output::warn, config::Config};

/// The host-path mounts the configuration asks for, when it does.
///
/// Three settings name a host path the engine reads in the container:
/// the prompt cache, the request records, and a chat template. Each
/// mounts at its own container path and the env names that path. A
/// directory that cannot be created skips its mount with a warning,
/// because a cache that silently stays in RAM is the failure the
/// upstream warns about.
pub(super) fn push_host_path_mounts(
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
pub(super) fn push_npu_mount(volumes: &mut Vec<VolumeSpec>, npu_dir: &Path) {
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
pub(super) fn push_mounts(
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
        push_npu_mount(volumes, dir);
    }
}
