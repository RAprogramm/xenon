// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

use crate::{
    config::Config,
    error::AppResult,
    models::commands::estimate_download_size,
    npu::manifest::load_manifest_sync,
    registry::{
        ModelState, dir_size_human, held_context,
        local::load,
        model_dir, model_size_human, model_state,
        models::{ModelKey, ModelRegistry},
        npu::npu_dir
    },
    server::{last_used_model, running_model_key},
    size::parse_human_size
};

/// Model display info — populated from manifests
#[derive(Debug, Clone)]
pub struct ModelDisplay {
    /// The machine name of the row: the key for the registry models, the
    /// manifest id for the NPU sidecars, the catalog key for the added ones.
    /// `xenon model install` takes the two keys, never the manifest id. The
    /// name order, `--names-only`, and the `json` document read this.
    pub name:        String,
    /// The human label of the model — the catalog label for the registry
    /// models, the manifest id for the NPU sidecars, the record label for the
    /// added ones. The MODEL column prints it with the key the model commands
    /// take beside it; the name order, `--names-only`, and the `json` document
    /// read the two apart.
    pub label:       String,
    pub group:       ModelGroup,
    pub state:       ModelState,
    pub running:     bool,
    pub last_used:   bool,
    pub size:        String,
    pub local_path:  Option<String>,
    pub remote_url:  String,
    pub image:       Option<String>,
    pub context:     Option<u64>,
    pub description: String,
    pub npu_info:    Option<NpuModelInfo>
}

/// NPU model info from manifest
#[derive(Debug, Clone)]
pub struct NpuModelInfo {
    pub task:     String,
    pub devices:  String,
    pub repo:     String,
    pub revision: String
}

/// Model group for grouping
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelGroup {
    GpuMain,
    GpuPreview,
    NpuSidecar,
    Local
}

#[must_use]
pub const fn matches_filter(model: &ModelDisplay, filter: &crate::cli::args::ModelFilter) -> bool {
    match filter {
        crate::cli::args::ModelFilter::All | crate::cli::args::ModelFilter::Remote => true,
        crate::cli::args::ModelFilter::Installed => model.state.on_disk(),
        crate::cli::args::ModelFilter::Available => matches!(model.state, ModelState::Missing),
        crate::cli::args::ModelFilter::Running => model.running,
        crate::cli::args::ModelFilter::Gpu => {
            matches!(
                model.group,
                ModelGroup::GpuMain | ModelGroup::GpuPreview | ModelGroup::Local
            )
        }
        crate::cli::args::ModelFilter::Npu => matches!(model.group, ModelGroup::NpuSidecar)
    }
}

/// The size in bytes of a size the table shows.
fn size_in_bytes(text: &str) -> u64 {
    let text = text.trim().trim_start_matches('~');
    if text == "-" || text.is_empty() {
        return 0;
    }
    parse_human_size(text).unwrap_or(0)
}

/// The rank of a model in the status order.
const fn status_rank(model: &ModelDisplay) -> u8 {
    if model.running {
        0
    } else if model.state.on_disk() {
        1
    } else {
        2
    }
}

pub fn sort_models(models: &mut [ModelDisplay], sort_by: crate::cli::args::SortBy, reverse: bool) {
    models.sort_by(|a, b| {
        let ord = match sort_by {
            crate::cli::args::SortBy::Name => a.name.cmp(&b.name),
            crate::cli::args::SortBy::Size => size_in_bytes(&a.size).cmp(&size_in_bytes(&b.size)),
            crate::cli::args::SortBy::Status => status_rank(a).cmp(&status_rank(b)),
            crate::cli::args::SortBy::LastUsed => {
                i32::from(b.last_used).cmp(&i32::from(a.last_used))
            }
        };
        if reverse { ord.reverse() } else { ord }
    });
}

/// The model row one GPU model is shown by.
///
/// # Arguments
///
/// * `key` — the model the row stands for.
/// * `group` — the group the row is listed under.
/// * `description` — the line the row carries under the name.
/// * `config` — where the model folders live.
/// * `running` — the model the server runs now.
/// * `last_used` — the model the last `model use` picked.
fn display_for_key(
    key: ModelKey,
    group: ModelGroup,
    description: String,
    config: &Config,
    running: Option<ModelKey>,
    last_used: ModelKey
) -> ModelDisplay {
    let registry = ModelRegistry::from_key(key);
    let dir = model_dir(key, config);
    let state = model_state(key, config);
    let size = if state.on_disk() {
        model_size_human(&key, config)
    } else {
        estimate_download_size(key, config)
    };
    let context = held_context(&registry, config);
    ModelDisplay {
        name: key.to_string(),
        label: key.display_label(),
        group,
        state,
        running: running == Some(key),
        last_used: last_used == key,
        size,
        local_path: state.on_disk().then(|| dir.to_string_lossy().to_string()),
        remote_url: key
            .source_repo()
            .map_or_default(|repo| format!("https://huggingface.co/{repo}")),
        image: registry.image,
        context,
        description,
        npu_info: None
    }
}

/// The models that run on the GPU and hold the weights.
fn main_model_displays(
    config: &Config,
    running: Option<ModelKey>,
    last_used: ModelKey
) -> Vec<ModelDisplay> {
    let main_models = [
        (ModelKey::Qwen, "qwen38-flash-next-v2.hgn"),
        (ModelKey::Qwen27B, "qwen38-27b-ht4.hgn"),
        (ModelKey::Qwen4_35B, "qwen4-35b-a3b-ht4.hgn")
    ];
    main_models
        .into_iter()
        .map(|(key, default_checkpoint)| {
            display_for_key(
                key,
                ModelGroup::GpuMain,
                quant_tag_for_checkpoint(default_checkpoint),
                config,
                running,
                last_used
            )
        })
        .collect()
}

/// The models that run on the GPU and serve a task of their own.
fn preview_model_displays(
    config: &Config,
    running: Option<ModelKey>,
    last_used: ModelKey
) -> Vec<ModelDisplay> {
    [ModelKey::Inkling, ModelKey::Flint]
        .into_iter()
        .map(|key| {
            display_for_key(
                key,
                ModelGroup::GpuPreview,
                String::new(),
                config,
                running,
                last_used
            )
        })
        .collect()
}

/// The models the NPU sidecar holds, as the image manifest names them.
fn npu_model_displays(config: &Config) -> Vec<ModelDisplay> {
    let Ok(manifest) = load_manifest_sync(config) else {
        return Vec::new();
    };
    manifest
        .models
        .iter()
        .map(|(id, npu_model)| {
            let npu_model_dir = npu_dir().join(id);
            let holds_files = npu_model_dir.exists()
                && npu_model_dir
                    .read_dir()
                    .is_ok_and(|mut entries| entries.next().is_some());
            let state = if holds_files {
                ModelState::Complete
            } else {
                ModelState::Missing
            };
            let size = if state.on_disk() {
                let measured = dir_size_human(&npu_model_dir);
                if measured == "-" || measured.starts_with("0 ") {
                    let gib = npu_model.total_size_gib();
                    if gib > 0.0 {
                        format!("~{gib:.1} GiB")
                    } else {
                        measured
                    }
                } else {
                    measured
                }
            } else {
                let gib = npu_model.total_size_gib();
                if gib > 0.0 {
                    format!("{gib:.1} GiB")
                } else {
                    "—".to_string()
                }
            };
            ModelDisplay {
                name: id.clone(),
                label: id.clone(),
                group: ModelGroup::NpuSidecar,
                state,
                running: false,
                last_used: false,
                size,
                local_path: state
                    .on_disk()
                    .then(|| npu_model_dir.to_string_lossy().to_string()),
                remote_url: format!("https://huggingface.co/{}", npu_model.repo),
                image: None,
                context: None,
                description: String::new(),
                npu_info: Some(NpuModelInfo {
                    task:     npu_model.task.clone(),
                    devices:  npu_model.devices.clone(),
                    repo:     npu_model.repo.clone(),
                    revision: npu_model.revision.clone()
                })
            }
        })
        .collect()
}

/// The models the user added, as the local catalog lists them.
fn local_model_displays(config: &Config) -> Vec<ModelDisplay> {
    let Ok(catalog) = load() else {
        return Vec::new();
    };
    catalog
        .iter()
        .map(|entry| {
            let dir = entry.dir(config);
            let downloaded = entry.is_downloaded(config);
            ModelDisplay {
                name:        entry.model.key.clone(),
                label:       entry.model.label.clone(),
                group:       ModelGroup::Local,
                state:       if downloaded {
                    ModelState::Complete
                } else {
                    ModelState::Missing
                },
                running:     false,
                last_used:   false,
                size:        if downloaded {
                    dir_size_human(&dir)
                } else {
                    format!(
                        "~{} GiB",
                        crate::registry::gibibytes(entry.model.total_bytes())
                    )
                },
                local_path:  downloaded.then(|| dir.to_string_lossy().to_string()),
                remote_url:  format!("https://huggingface.co/{}", entry.model.hf_repo),
                image:       None,
                context:     entry.model.context,
                description: format!(
                    "task={} · {}",
                    entry.task.as_str(),
                    quant_tag_for_checkpoint(
                        entry.model.checkpoint.as_deref().unwrap_or_default()
                    )
                ),
                npu_info:    None
            }
        })
        .collect()
}

/// Collect all model display info dynamically from manifests
/// Collect the model rows the table prints.
///
/// # Errors
///
/// Returns an error when the running model cannot be determined or the NPU
/// manifest cannot be read.
pub fn collect_model_displays(config: &Config) -> AppResult<Vec<ModelDisplay>> {
    let running = running_model_key()?;
    let last_used = last_used_model().unwrap_or(ModelKey::Qwen);
    let mut displays = main_model_displays(config, running, last_used);
    displays.extend(preview_model_displays(config, running, last_used));
    displays.extend(npu_model_displays(config));
    displays.extend(local_model_displays(config));
    Ok(displays)
}

/// The quantisation recipe a checkpoint names for itself.
///
/// A halogen checkpoint carries the recipe in the last dash-separated word of
/// its own file name — `ht4`, `ht43`, `v2`, `ht5` — so the tag is read from
/// the name instead of a list of the recipes known today. A name that carries
/// no recipe gets `quant`.
///
/// # Arguments
///
/// * `checkpoint` — the checkpoint file name, a path or a bare name.
fn quant_tag_for_checkpoint(checkpoint: &str) -> String {
    let name = checkpoint.rsplit('/').next().unwrap_or(checkpoint);
    let stem = name.split('.').next().unwrap_or(name);
    match stem.rsplit_once('-') {
        Some((_, word)) if word.len() > 1 => word.to_string(),
        _ => "quant".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row that carries only the printed name, enough for the name order.
    fn row(name: &str) -> ModelDisplay {
        ModelDisplay {
            name:        name.to_string(),
            label:       name.to_string(),
            group:       ModelGroup::NpuSidecar,
            state:       ModelState::Missing,
            running:     false,
            last_used:   false,
            size:        String::new(),
            local_path:  None,
            remote_url:  String::new(),
            image:       None,
            context:     None,
            description: String::new(),
            npu_info:    None
        }
    }

    #[test]
    fn the_name_order_follows_the_printed_name() {
        let mut rows = vec![row("qwen3-embedding-0.6b"), row("decider-0.8b")];
        sort_models(&mut rows, crate::cli::args::SortBy::Name, false);
        assert_eq!(rows[0].name, "decider-0.8b");
    }

    #[test]
    fn the_quant_tag_follows_the_checkpoint_name() {
        assert_eq!(quant_tag_for_checkpoint("qwen38-flash-next-v2.hgn"), "v2");
        assert_eq!(
            quant_tag_for_checkpoint("qwen38-flash-next-ht43.hgn"),
            "ht43"
        );
        assert_eq!(quant_tag_for_checkpoint("qwen38-27b-ht4.hgn"), "ht4");
        assert_eq!(quant_tag_for_checkpoint("qwen4-35b-a3b-ht5.hgn"), "ht5");
        assert_eq!(
            quant_tag_for_checkpoint("models/halogen/qwen4-35b-a3b-ht5.hgn"),
            "ht5"
        );
        assert_eq!(quant_tag_for_checkpoint("plain.hgn"), "quant");
    }
}
