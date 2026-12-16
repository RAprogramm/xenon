// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! CLI entry point for the `xenon` binary.

use std::{io::Write, process::ExitCode};

use clap::Parser;
use xenon::cli::{args::Cli, main::run};

#[tokio::main]
async fn main() -> ExitCode {
    restore_sigpipe_default();

    clap_complete::CompleteEnv::with_factory(|| {
        <xenon::cli::args::Cli as clap::CommandFactory>::command()
    })
    .completer("xenon")
    .complete();

    if let Some(code) = xenon::testing::run_stand_in() {
        return code;
    }

    if let Some(hook) = xenon::dev::hooks::invoked_hook() {
        return match xenon::dev::hooks::run(&hook) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => {
                let _ = writeln!(std::io::stderr(), "Error: {error}");
                ExitCode::FAILURE
            }
        };
    }

    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            xenon::notify::notify("Xenon", &format!("Error: {err}"));
            let _ = writeln!(std::io::stderr(), "Error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Restore the platform default for SIGPIPE.
///
/// Rust installs a SIGPIPE handler that turns a closed pipe into a broken-pipe
/// error, which `println!` reports by panicking. Under `panic = "abort"` that
/// panics into a core dump, so piping output into a tool that stops reading
/// early (`xenon model list | head`) used to abort the whole command. The
/// platform default kills the process silently instead, which is how every
/// other command-line tool behaves.
fn restore_sigpipe_default() {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}
