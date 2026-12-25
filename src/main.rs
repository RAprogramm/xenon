// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! CLI entry point for the `xenon` binary.

use std::{
    io::{IsTerminal, Write, stdout},
    process::ExitCode
};

use clap::{CommandFactory, FromArgMatches};
use xenon::cli::{args::Cli, help, main::run};

#[tokio::main]
async fn main() -> ExitCode {
    restore_sigpipe_default();
    clap_complete::CompleteEnv::with_factory(Cli::command)
        .completer("xenon")
        .complete();
    if let Some(code) = xenon::testing::run_stand_in() {
        return code;
    }
    if let Some(hook) = xenon::dev::hooks::invoked_hook() {
        return match xenon::dev::hooks::run(&hook) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => fail(&error)
        };
    }
    let cli = parse_cli();
    let desktop = desktop_error_channel(&cli);
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if desktop {
                xenon::notify::notify_error(&err);
            }
            fail(&err)
        }
    }
}

/// Whether a failure belongs on the desktop.
///
/// A terminal command prints its error, so the popup would repeat what the
/// user just read, and the detached runner reports through its spawner. A
/// command without a terminal — the widget timer, the boot autoload — has
/// stderr nobody watches, so the desktop notice is its channel.
fn desktop_error_channel(cli: &Cli) -> bool {
    !stdout().is_terminal() && !cli.runs_detached()
}

/// Parse the command line, with the root help printed under its groups.
fn parse_cli() -> Cli {
    let command = help::grouped(Cli::command());
    let matches = match command.try_get_matches() {
        Ok(matches) => matches,
        Err(error) => error.exit()
    };
    match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(error) => error.exit()
    }
}

/// Report the failure on stderr and return the failure code.
fn fail(error: &dyn std::fmt::Display) -> ExitCode {
    let _ = writeln!(std::io::stderr(), "Error: {error}");
    ExitCode::FAILURE
}

/// Restore the platform default for SIGPIPE.
///
/// Rust installs a SIGPIPE handler that turns a closed pipe into a broken-pipe
/// error, which `println!` reports by panicking. Under `panic = "abort"` that
/// panics into a core dump, so piping output into a tool that stops reading
/// early (`xenon model list | head`) used to abort the whole command. The
/// platform default kills the process silently instead, which is how every
/// other command-line tool behaves.
///
/// # Notes
///
/// - SAFETY: this runs before any thread exists, and `SIG_DFL` restores the
///   platform's own handler instead of installing a Rust function.
fn restore_sigpipe_default() {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}
