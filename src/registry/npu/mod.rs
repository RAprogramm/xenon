// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU sidecar management — manifest parsing, device detection, model
//! definitions.

mod manifest;
mod model;
mod queries;

pub use manifest::NpuManifest;
pub use model::{FetchTask, ModelCheckResult, NpuDevice, NpuModel, NpuModelFile};
pub use queries::{
    host_memory_gib, model_size_bytes, model_size_gib, npu_device_for_container, npu_dir,
    npu_models, npu_wanted, task_for_model
};
