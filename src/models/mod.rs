// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Model commands — list, install, delete, use, detail.

pub mod commands;
pub mod status;
pub mod table;

pub use commands::{detail_model, install_model, remove_model, switch_model};
pub use table::print_models_table;
