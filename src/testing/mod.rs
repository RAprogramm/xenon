// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The stand-ins the integration tests run against.
//!
//! The application calls `podman` and `curl` as external programs. The
//! integration tests need those calls to land somewhere harmless, so the
//! binary answers them itself when it runs under one of those names: the test
//! links the binary to a file called `podman` or `curl`, puts that folder on
//! the search path, and the real server never notices the test.

pub mod curl;
pub mod podman;

use std::path::Path;

/// The stand-in that matches the program name.
///
/// # Arguments
///
/// * `program` — the name the binary was called under.
///
/// # Returns
///
/// `true` when the name belongs to a stand-in.
#[must_use]
pub fn is_stand_in(program: &str) -> bool {
    program == "podman" || program == "curl"
}

/// The name the binary was called under.
#[must_use]
pub fn program_name() -> Option<String> {
    std::env::args_os().next().and_then(|argument| {
        Path::new(&argument)
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
    })
}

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
        _ => None,
    }
}
