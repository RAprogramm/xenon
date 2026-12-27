// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Reading the live server: health, slots, metrics and container state.

mod container;
mod metrics;
mod probe;

pub use container::{ServiceMemory, container_memory, container_status, search_status};
pub use metrics::{MetricsResponse, query_metrics};
pub use probe::{query_health, query_npu_served, query_slot_state};
