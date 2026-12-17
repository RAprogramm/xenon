// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Status — the CLI itself, the machine, the server, and the loaded models
//! with the memory each takes.

mod output;
mod print;
mod query;
mod report;
mod text;

pub use output::{SearchStatus, StatusOutput, server_status};
pub use print::print_cli;
pub use report::{StatusReport, build_status_report, collect_warnings};
