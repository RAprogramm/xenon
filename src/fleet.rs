// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! One view of the fleet: every model the machine can serve.
//!
//! The knowledge about models lives in four places — the task catalog, the
//! upstream registry, the files on disk, and the running server. This module
//! merges them into one answer, so a consumer (the CLI tables today, the MCP
//! tools later) reads the fleet from one call instead of four sources.

use crate::{
    config::Config,
    model_catalog::{self, Device, Task},
    registry::{
        model_state,
        models::{MODEL_KEYS, ModelKey},
        npu::npu_dir
    }
};

/// Where a model sits right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FleetState {
    /// The model the running server serves.
    Running,
    /// Every file the catalog lists is on disk.
    Installed,
    /// Some files are on disk; the set is incomplete.
    Partial,
    /// Nothing is on disk.
    Missing
}

/// One model of the fleet, big or small.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetModel {
    /// The name a request names: the registry key for a big model, the
    /// served id for a small one.
    pub name:   String,
    /// The human-readable name.
    pub label:  String,
    /// Every task the model serves.
    pub tasks:  Vec<Task>,
    /// The device the model runs on.
    pub device: Device,
    /// Where the model sits right now.
    pub state:  FleetState,
    /// Whether this is the model the running server serves.
    pub active: bool
}

impl FleetModel {
    /// Whether the model serves the task.
    #[must_use]
    pub fn serves(&self, task: Task) -> bool {
        self.tasks.contains(&task)
    }
}

/// The fleet: the big models first, the small ones after, in catalog order.
///
/// # Arguments
///
/// * `config` — the configuration the model directories come from.
/// * `active` — the registry key the running server serves, when one runs.
#[must_use]
pub fn view(config: &Config, active: Option<ModelKey>) -> Vec<FleetModel> {
    view_in(config, &npu_dir(), active)
}

/// The fleet against an explicit NPU directory.
///
/// Split from [`view`] so tests can point at a sandbox instead of the home
/// directory.
#[must_use]
pub fn view_in(
    config: &Config,
    npu_dir: &std::path::Path,
    active: Option<ModelKey>
) -> Vec<FleetModel> {
    let mut fleet = Vec::new();
    for key in MODEL_KEYS {
        let entry = model_catalog::info(key.as_str());
        let state = model_state(*key, config);
        fleet.push(FleetModel {
            name:   key.as_str().to_string(),
            label:  key.label().to_string(),
            tasks:  entry.map_or_else(Vec::new, |entry| entry.tasks.to_vec()),
            device: Device::Gpu,
            state:  big_state(state, active == Some(*key)),
            active: active == Some(*key)
        });
    }
    for entry in model_catalog::SMALL_MODELS {
        if entry.is_custom() {
            continue;
        }
        let state = npu_state(npu_dir, entry.name);
        fleet.push(FleetModel {
            name: entry.name.to_string(),
            label: entry.name.to_string(),
            tasks: entry.tasks.to_vec(),
            device: Device::Npu,
            state,
            active: false
        });
    }
    fleet
}

/// The big model's fleet state from the on-disk check.
const fn big_state(state: crate::registry::ModelState, running: bool) -> FleetState {
    match state {
        crate::registry::ModelState::Complete => {
            if running {
                FleetState::Running
            } else {
                FleetState::Installed
            }
        }
        crate::registry::ModelState::Partial => FleetState::Partial,
        crate::registry::ModelState::Missing => FleetState::Missing
    }
}

/// The small model's fleet state from its files under the NPU directory.
fn npu_state(npu_dir: &std::path::Path, name: &str) -> FleetState {
    let dir = npu_dir.join(name);
    if dir.is_dir() {
        FleetState::Installed
    } else {
        FleetState::Missing
    }
}

/// The models that serve one task, in fleet order.
#[must_use]
pub fn by_task(fleet: &[FleetModel], task: Task) -> Vec<&FleetModel> {
    fleet
        .iter()
        .filter(|model| model.tasks.contains(&task))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs::create_dir_all;

    use super::*;

    /// A config pointed at a model tree of its own, in a directory that goes
    /// away with the test.
    fn sandbox_config(tag: &str) -> (tempfile::TempDir, Config) {
        let root = tempfile::Builder::new()
            .prefix(&format!("xenon-fleet-{tag}-"))
            .tempdir()
            .expect("fleet dir");
        create_dir_all(root.path().join("qwen4-35b")).expect("qwen4 dir");
        create_dir_all(root.path().join("npu").join("qwen3.5-2b")).expect("npu dir");
        let config = Config {
            models_dir: Some(root.path().to_path_buf()),
            ..Config::default()
        };
        (root, config)
    }

    #[test]
    fn the_fleet_lists_both_devices_in_catalog_order() {
        let (dir, config) = sandbox_config("order");
        let npu = dir.path().join("npu");
        let fleet = view_in(&config, &npu, None);
        let big: Vec<&str> = fleet
            .iter()
            .filter(|model| model.device == Device::Gpu)
            .map(|model| model.name.as_str())
            .collect();
        assert_eq!(big, ["qwen3.8", "inkling", "flint", "qwen27b", "qwen4-35b"]);
        let small = fleet
            .iter()
            .filter(|model| model.device == Device::Npu)
            .count();
        assert!(small >= 15, "the vendor NPU models are listed");
    }

    #[test]
    fn the_running_model_is_active_and_the_rest_are_not() {
        let (dir, config) = sandbox_config("states");
        let npu = dir.path().join("npu");
        let fleet = view_in(&config, &npu, Some(ModelKey::Qwen4_35B));
        let qwen4 = fleet
            .iter()
            .find(|model| model.name == "qwen4-35b")
            .unwrap_or_else(|| panic!("qwen4-35b in the fleet"));
        assert!(qwen4.active);
        assert!(qwen4.serves(Task::Text) && qwen4.serves(Task::Image));
        let flash = fleet
            .iter()
            .find(|model| model.name == "qwen3.8")
            .unwrap_or_else(|| panic!("qwen3.8 in the fleet"));
        assert!(!flash.active);
        assert!(flash.serves(Task::Text) && flash.serves(Task::Image));
    }

    #[test]
    fn an_npu_model_with_files_reads_installed() {
        let (dir, config) = sandbox_config("npu");
        let npu = dir.path().join("npu");
        create_dir_all(npu.join("qwen3.5-2b")).expect("npu model dir");
        let fleet = view_in(&config, &npu, None);
        let generate = fleet
            .iter()
            .find(|model| model.name == "qwen3.5-2b")
            .unwrap_or_else(|| panic!("qwen3.5-2b in the fleet"));
        assert_eq!(generate.state, FleetState::Installed);
        assert_eq!(generate.device, Device::Npu);
        let flux = fleet
            .iter()
            .find(|model| model.name == "flux2-klein-4b")
            .unwrap_or_else(|| panic!("flux in the fleet"));
        assert_eq!(flux.state, FleetState::Missing);
    }

    #[test]
    fn by_task_names_the_models_that_serve_images() {
        let (dir, config) = sandbox_config("task");
        let npu = dir.path().join("npu");
        let fleet = view_in(&config, &npu, None);
        let images = by_task(&fleet, Task::Image);
        let names: Vec<&str> = images.iter().map(|model| model.name.as_str()).collect();
        assert!(names.contains(&"qwen4-35b"));
        assert!(names.contains(&"flux2-klein-4b"));
        assert!(
            names.contains(&"qwen3.8"),
            "flash-next reads images with its vision tower: {names:?}"
        );
    }
}
