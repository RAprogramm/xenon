// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

pub mod cells;
pub mod display;

pub use cells::format_context;
pub use display::{
    ModelDisplay, ModelGroup, NpuModelInfo, collect_model_displays, matches_filter, sort_models
};
