// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! CLI module — argument parsing, dispatch, and output.

pub mod args;
pub mod find;
pub mod handlers;
pub mod help;
pub mod main;
pub mod output;
pub mod report;
pub mod schema;
pub mod spinner;

pub use args::Cli;
