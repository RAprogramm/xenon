// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The config writer — writes config.env with backup.

mod core;
mod policy;
mod runtime;
mod server;

pub use core::write_config;
