// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Run a model — preflight, weights check, container start.

mod connection;
mod signals;
mod startup;

pub use connection::chat_endpoint;
pub use startup::{RunOptions, check_machine, run_model};
