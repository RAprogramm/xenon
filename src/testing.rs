// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The stand-ins the integration tests run against.
//!
//! The application calls `podman` and `curl` as external programs. The
//! integration tests need those calls to land somewhere harmless, so the
//! binary answers them itself when it runs under one of those names: the
//! test links the binary to a file called `podman` or `curl`, puts that
//! folder on the search path, and the real server never notices the test.

use crate::dev::hooks::program_name;
pub mod curl;
#[cfg(test)]
pub mod mock_server;
pub mod podman;

/// Run the stand-in that matches the program name.
///
/// # Returns
///
/// The exit code of the stand-in, or `None` when the name belongs to no
/// stand-in.
#[must_use]
pub fn run_stand_in() -> Option<std::process::ExitCode> {
    let program = program_name()?;
    match program.as_str() {
        "podman" => Some(podman::run()),
        "curl" => Some(curl::run()),
        _ => None
    }
}
