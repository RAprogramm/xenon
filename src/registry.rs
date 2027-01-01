// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Model Registry — single source of truth for models, containers, and NPU
//! sidecars.

pub mod container;
mod dir;
pub mod local;
pub mod models;
mod native;
pub mod npu;
pub(crate) mod size;
mod state;
pub mod upstream;

pub use container::{ContainerSpec, GpuArgs, NpuMount, PublishArgs};
pub use dir::model_dir;
pub use local::{LocalModel, local_dir, on_disk, parse_source, scan};
pub use models::{MAIN_CONTAINER, MODEL_KEYS, ModelKey, ModelLabel, ModelRegistry};
pub use native::held_context;
pub use npu::{NpuDevice, NpuManifest, NpuModel};
pub use size::{dir_size_human, gibibytes, model_size_human};
pub(crate) use state::resolve_shared_container_model;
pub use state::{
    ModelState, model_state, running_added_model, running_model_key, running_model_key_async,
    running_model_name, running_model_name_async, server_running
};
