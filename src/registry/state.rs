// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Model folder states and which model a running container serves.

use super::{
    dir::model_dir,
    models::{MAIN_CONTAINER, MODEL_KEYS, ModelKey}
};
use crate::{
    cli::output::warn,
    config::{Config, load_machine_settings, state::last_used_model},
    error::{AppError, AppResult},
    podman::{container_env, container_mount_source, podman_stdout},
    registry::upstream::current,
    weights::{selected_checkpoint, weights_check}
};

/// What a model's folder on disk holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelState {
    /// The folder is missing or empty.
    Missing,
    /// The folder holds files, but not every file the model needs, or not
    /// at the size it should carry.
    Partial,
    /// Every file the model needs is in place.
    Complete
}

impl ModelState {
    /// Whether the folder holds anything at all.
    #[must_use]
    pub const fn on_disk(self) -> bool {
        !matches!(self, Self::Missing)
    }
}

/// Read the state of a model's folder.
///
/// A folder that holds files is measured against what the model needs: the
/// catalog models against every file their entry publishes, the main model
/// against the exact sizes the catalog gives the files its checkpoint
/// reads. A folder left by an interrupted download reads `Partial`, so the
/// install path resumes it instead of calling it done. A model the catalog
/// carries no entry for counts as complete once its folder holds something.
///
/// # Arguments
///
/// * `key` — the model whose folder is read.
/// * `config` — the configuration the folder and the checkpoint come from.
#[must_use]
pub fn model_state(key: ModelKey, config: &Config) -> ModelState {
    let dir = model_dir(key, config);
    let holds_files = dir.exists() && dir.read_dir().is_ok_and(|mut d| d.next().is_some());
    if !holds_files {
        return ModelState::Missing;
    }
    let catalog = current();
    if key == ModelKey::Qwen {
        let Some(entry) = catalog.model(key.upstream_key()) else {
            return ModelState::Complete;
        };
        let vision = config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = selected_checkpoint(config);
        let table: Vec<crate::weights::RemoteFileInfo> = entry
            .files
            .iter()
            .map(|file| crate::weights::RemoteFileInfo {
                path:   file.path.clone(),
                sha256: file.sha256.clone().unwrap_or_default(),
                size:   file.size
            })
            .collect();
        let complete = weights_check(&dir, vision, &checkpoint, Some(&table))
            .is_ok_and(|check| check.is_ok());
        return if complete {
            ModelState::Complete
        } else {
            ModelState::Partial
        };
    }
    match catalog.model(key.upstream_key()) {
        Some(entry) if entry.files_complete(&dir) => ModelState::Complete,
        Some(_) => ModelState::Partial,
        None => ModelState::Complete
    }
}

/// Resolve which of the models that share a container is actually running.
///
/// Qwen, `Qwen27B` and `Qwen4_35B` all use the `halogen-flash` container, so
/// the container name alone cannot tell them apart. The server's own answer is
/// the one truth: `/health` names what it serves. The container's
/// `HALOGEN_CHECKPOINT` stands in when the server does not answer, and the
/// persisted last-used model when neither can be read.
pub fn resolve_shared_container_model() -> ModelKey {
    served_model_key().unwrap_or_else(recorded_model_key)
}

/// The model the machine's own records name when the engine does not.
fn recorded_model_key() -> ModelKey {
    if let Some(checkpoint) = container_checkpoint(MAIN_CONTAINER) {
        let lower = checkpoint.to_ascii_lowercase();
        if lower.contains("27b") {
            return ModelKey::Qwen27B;
        }
        if lower.contains("35b") {
            return ModelKey::Qwen4_35B;
        }
        return ModelKey::Qwen;
    }
    match last_used_model().as_deref() {
        Some("qwen27b") => ModelKey::Qwen27B,
        Some("qwen4-35b") => ModelKey::Qwen4_35B,
        _ => ModelKey::Qwen
    }
}

/// The health probe waits this long for the engine's answer.
///
/// The engine answers its first probe after an idle stretch in about a
/// second; a bound under that turns a live engine into a false "not
/// running" on every probe of an idle server. A server that is down
/// refuses the connection at once, so the bound costs nothing there.
const HEALTH_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// The `/health` body the engine returns, when it answers.
///
/// `ureq` reads it because the answer is needed from code that runs inside the
/// async runtime and from code that runs outside it. A server that stays
/// silent gives no answer here: the caller falls back to the records.
fn health_body() -> Option<serde_json::Value> {
    let config = load_machine_settings()?;
    let url = format!("http://127.0.0.1:{}/health", config.server_port());
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(HEALTH_PROBE_TIMEOUT))
        .build()
        .into();
    let mut response = agent.get(&url).call().ok()?;
    let body = response.body_mut().read_to_string().ok()?;
    serde_json::from_str(&body).ok()
}

/// The model a `/health` body names, when the name maps to a model key.
fn model_key_from_health(body: &serde_json::Value) -> Option<ModelKey> {
    body.get("model")
        .and_then(serde_json::Value::as_str)
        .and_then(ModelKey::from_served_name)
}

/// The evidence a `/health` body carries that marks it as the machine's own
/// engine: the `checkpoint_format` field, which only a Halogen Flash engine
/// states. A different service on the port answers without it, and the model
/// name it carries is not a fact about this machine.
fn health_is_halogen(body: &serde_json::Value) -> bool {
    body.get("checkpoint_format").is_some()
}

/// The model the server names for itself, when it answers.
fn served_model_key() -> Option<ModelKey> {
    health_body().as_ref().and_then(model_key_from_health)
}

/// Read the `HALOGEN_CHECKPOINT` of a running container, if any.
fn container_checkpoint(name: &str) -> Option<String> {
    container_env(name).ok()?.into_iter().find_map(|line| {
        line.strip_prefix("HALOGEN_CHECKPOINT=")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    })
}

/// The names of all running containers.
///
/// # Errors
///
/// Returns an error when podman cannot answer or answers with a failure.
fn running_container_names() -> AppResult<Vec<String>> {
    let stdout = podman_stdout(&["ps", "--format", "{{.Names}}"])?;
    Ok(stdout.split_whitespace().map(str::to_string).collect())
}

/// Returns the model key of the running model, if any.
///
/// The engine's own `/health` answer is the truth when Podman's container state
/// has drifted from the processes it still runs: a live engine that names a
/// model is running even when `podman ps` omits the container. The answer
/// counts as the engine's only when it carries Halogen's evidence, so a
/// different service on the port cannot name a model the machine does not
/// run.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn running_model_key() -> AppResult<Option<ModelKey>> {
    let running = running_container_names()?;
    for key in MODEL_KEYS {
        let container = key.container_name();
        if running.iter().any(|c| c == container) {
            if container == MAIN_CONTAINER {
                return Ok(Some(resolve_shared_container_model()));
            }
            return Ok(Some(*key));
        }
    }
    if let Some(body) = health_body()
        && health_is_halogen(&body)
        && body
            .get("model")
            .and_then(serde_json::Value::as_str)
            .is_some()
    {
        return Ok(Some(
            model_key_from_health(&body).unwrap_or_else(recorded_model_key)
        ));
    }
    Ok(None)
}

/// The running model on a blocking thread: podman and the health probe
/// both block, and code inside the async runtime must not wait on them.
///
/// # Errors
///
/// Returns an error when the operation fails or the blocking thread does
/// not come back.
pub async fn running_model_key_async() -> AppResult<Option<ModelKey>> {
    tokio::task::spawn_blocking(running_model_key)
        .await
        .map_err(|error| AppError::Generic {
            message: format!("the running model check failed: {error}")
        })?
}

/// The running model's name on a blocking thread, for the same reason as
/// [`running_model_key_async`].
///
/// # Errors
///
/// Returns an error when the operation fails or the blocking thread does
/// not come back.
pub async fn running_model_name_async() -> AppResult<Option<String>> {
    tokio::task::spawn_blocking(running_model_name)
        .await
        .map_err(|error| AppError::Generic {
            message: format!("the running model check failed: {error}")
        })?
}

/// The name of the running model: a stock key or an added model's key.
///
/// An added model runs in the main container under a checkpoint name the
/// stock models can share, so the container's `/models` mount source comes
/// first: the folder on disk names the model the way only the machine knows
/// it. The stock answer stands in when no added folder is mounted.
///
/// # Errors
///
/// Returns an error when podman cannot answer which containers run.
pub fn running_model_name() -> AppResult<Option<String>> {
    let running = running_container_names()?;
    if running.iter().any(|container| container == MAIN_CONTAINER) {
        if let Some(name) = added_model_in_main() {
            return Ok(Some(name));
        }
        return Ok(Some(resolve_shared_container_model().to_string()));
    }
    for key in MODEL_KEYS {
        if running
            .iter()
            .any(|container| container == key.container_name())
        {
            return Ok(Some(key.to_string()));
        }
    }
    Ok(None)
}

/// The added model whose weights folder the main container mounts, when any.
fn added_model_in_main() -> Option<String> {
    running_added_model().map(|(key, _, _)| key)
}

/// The added model the main container runs: its key, its label, and the
/// weights folder it mounts from.
///
/// The answer is the machine's own view of what the server serves: the
/// mount source is the one fact only this machine knows, and it names the
/// added model even when it shares a checkpoint filename with a stock one.
#[must_use]
pub fn running_added_model() -> Option<(String, String, std::path::PathBuf)> {
    let config = load_machine_settings()?;
    let source = container_mount_source(MAIN_CONTAINER, "/models")?;
    let source = source.trim_end_matches('/');
    super::local::load()
        .ok()?
        .into_iter()
        .find(|entry| entry.dir(&config).to_string_lossy().trim_end_matches('/') == source)
        .map(|entry| {
            (
                entry.model.key.clone(),
                entry.model.label.clone(),
                entry.dir(&config)
            )
        })
}

/// Check if any model is running.
///
/// A machine that cannot answer is reported as not running, and says so: the
/// answer "nothing runs" and the answer "podman did not answer" lead to
/// different next steps.
#[must_use]
pub fn server_running() -> bool {
    match running_model_key() {
        Ok(key) => key.is_some(),
        Err(error) => {
            warn(&format!("The running model is unknown: {error}"));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, remove_file, write};

    use super::*;
    use crate::{config::Config, registry::upstream::current};

    /// A configuration pointed at a fresh models folder.
    fn test_config(root: &tempfile::TempDir) -> Config {
        Config {
            models_dir: Some(root.path().join("qwen")),
            ..Config::default()
        }
    }

    #[test]
    fn a_live_health_body_names_the_model_it_serves() {
        let body = serde_json::json!({"model": "halogen-qwen4-35b-a3b"});
        assert_eq!(model_key_from_health(&body), Some(ModelKey::Qwen4_35B));
        let npu = serde_json::json!({"model": "qwen3-asr-0.6b"});
        assert_eq!(model_key_from_health(&npu), None);
        let bare = serde_json::json!({"context": 262_144});
        assert_eq!(model_key_from_health(&bare), None);
    }

    /// A `/health` answer without the engine's own evidence is not the
    /// machine's engine: a different service on the port names a model the
    /// machine does not run, and its answer must not reach the records.
    #[test]
    fn a_health_body_without_halogen_evidence_is_not_the_engine() {
        let foreign = serde_json::json!({"model": "other"});
        assert!(
            !health_is_halogen(&foreign),
            "a bare model name carries no engine evidence"
        );
        let engine = serde_json::json!({
            "model": "halogen-qwen4-35b-a3b",
            "checkpoint_format": "hgn"
        });
        assert!(
            health_is_halogen(&engine),
            "the checkpoint format marks the engine"
        );
    }

    #[test]
    fn model_state_reads_what_the_folder_holds() {
        let root = tempfile::tempdir().unwrap();
        let config = test_config(&root);
        let dir = model_dir(ModelKey::Qwen27B, &config);
        assert_eq!(model_state(ModelKey::Qwen27B, &config), ModelState::Missing);
        create_dir_all(&dir).unwrap();
        write(dir.join("stray"), b"x").unwrap();
        assert_eq!(model_state(ModelKey::Qwen27B, &config), ModelState::Partial);
        remove_file(dir.join("stray")).unwrap();
        let catalog = current();
        let entry = catalog.model(ModelKey::Qwen27B.upstream_key()).unwrap();
        for file in &entry.files {
            let path = dir.join(&file.path);
            if let Some(parent) = path.parent() {
                create_dir_all(parent).unwrap();
            }
            let handle = std::fs::File::create(&path).unwrap();
            handle.set_len(file.size).unwrap();
        }
        assert_eq!(
            model_state(ModelKey::Qwen27B, &config),
            ModelState::Complete
        );
    }

    #[test]
    fn the_main_model_is_measured_against_the_catalog_sizes() {
        let root = tempfile::tempdir().unwrap();
        let config = test_config(&root);
        let dir = model_dir(ModelKey::Qwen, &config);
        create_dir_all(&dir).unwrap();
        let catalog = current();
        let entry = catalog.model(ModelKey::Qwen.upstream_key()).unwrap();
        let needed = [
            crate::weights::CHECKPOINT_FILE_V2,
            crate::weights::NGRAM_FILE,
            crate::weights::TOKENIZER_REQUIRED[0],
            crate::weights::TOKENIZER_REQUIRED[1]
        ];
        for name in needed {
            let file = entry.files.iter().find(|f| f.path == name).unwrap();
            let path = dir.join(name);
            if let Some(parent) = path.parent() {
                create_dir_all(parent).unwrap();
            }
            std::fs::File::create(&path)
                .unwrap()
                .set_len(file.size)
                .unwrap();
        }
        assert_eq!(model_state(ModelKey::Qwen, &config), ModelState::Complete);
        let v2 = dir.join(crate::weights::CHECKPOINT_FILE_V2);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&v2)
            .unwrap()
            .set_len(1)
            .unwrap();
        assert_eq!(model_state(ModelKey::Qwen, &config), ModelState::Partial);
    }
}
