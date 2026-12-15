// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! CLI entry point for the `hfs` binary.

use std::{io::Write, process::ExitCode};

use clap::Parser;
use hfs::cli::{args::Cli, main::run};

#[tokio::main]
async fn main() -> ExitCode {
    restore_sigpipe_default();

    clap_complete::CompleteEnv::with_factory(|| {
        <hfs::cli::args::Cli as clap::CommandFactory>::command()
    })
    .completer("hfs")
    .complete();

    if let Some(code) = hfs::testing::run_stand_in() {
        return code;
    }

    if let Some(hook) = hfs::dev::hooks::invoked_hook() {
        return match hfs::dev::hooks::run(&hook) {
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
            hfs::notify::notify("Halogen Flash", &format!("Error: {err}"));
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
/// early (`hfs model list | head`) used to abort the whole command. The
/// platform default kills the process silently instead, which is how every
/// other command-line tool behaves.
fn restore_sigpipe_default() {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}
