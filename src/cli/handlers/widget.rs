// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The command that feeds the Mandara widget: the status and the log as two
//! plain files in the state directory.

mod env;
mod log;
mod systemd;

pub use systemd::run;
