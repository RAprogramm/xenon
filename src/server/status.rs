// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Status — the CLI itself, the machine, the server, and the models the
//! server serves, each with the state it is in and the memory it takes.

pub mod output;
pub(crate) mod query;
pub(crate) mod report;
pub(crate) mod text;
pub use output::{SearchStatus, StatusOutput, server_status};
pub use report::{build_status_report, collect_warnings};
