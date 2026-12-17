// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT
//! Professional models table using comfy-table — dynamic from manifests.

mod cells;
mod display;
mod print;

pub use cells::format_context;
pub use display::{ModelDisplay, ModelGroup, NpuModelInfo};
pub use print::print_models_table;
