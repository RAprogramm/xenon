// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Xenon — unified management for the Halogen Flash server and models.
//!
//! The library exposes the implementation used by the `xenon` binary so that
//! the CLI and plugin integrations share a single code path. The binary entry
//! point lives in `src/main.rs`.

pub mod advice;
pub mod cli;
pub mod completions;
pub mod config;
pub mod control;
pub mod dev;
pub mod error;
pub mod exit;
pub mod hash;
pub mod http;
pub mod integrations;
pub mod knowledge;
pub mod mcp;
pub mod model_catalog;
pub mod models;
pub mod notify;
pub mod npu;
pub mod observe;
pub mod paths;
pub mod podman;
pub mod preset;
pub mod preset_check;
pub mod protocol;
pub mod refresh;
pub mod registry;
pub mod server;
pub mod setup;
pub mod size;
pub mod system;
pub mod term;
pub mod testing;
pub mod time;
#[cfg(feature = "voice")]
pub mod voice;
pub mod weights;
