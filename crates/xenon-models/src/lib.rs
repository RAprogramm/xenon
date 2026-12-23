// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The shared data layer of the models: the catalog, the status document,
//! the rate-window math, and the hardware telemetry.
//!
//! Every surface of Xenon — the command line, the MCP server, the Mandara
//! widgets and the desktop application — describes the models, reads the
//! status document and measures the hardware through this crate, so the
//! facts are written once.

pub mod catalog;
pub mod rates;
pub mod status;
pub mod telemetry;
