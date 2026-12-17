// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Use/switch model — start selected model and wait until it answers.

mod launch;
mod options;
mod selection;
mod switch;

pub use options::{EngineOptions, UseOptions};
pub use selection::resolve_model;
pub use switch::use_model;
