// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! CLI entry point for the `xenon` binary.

use std::{
    io::{IsTerminal, stdout},
    process::ExitCode
};

use clap::{ArgMatches, CommandFactory, FromArgMatches};
use tracing::Instrument;
use xenon::cli::{args::Cli, help, main::run, report};

#[tokio::main]
async fn main() -> ExitCode {
    restore_sigpipe_default();
    let _journal = xenon::observe::init();
    xenon::observe::install_panic_hook();
    clap_complete::CompleteEnv::with_factory(Cli::command)
        .completer("xenon")
        .complete();
    if let Some(code) = xenon::testing::run_stand_in() {
        return code;
    }
    if let Some(hook) = xenon::dev::hooks::invoked_hook() {
        return match xenon::dev::hooks::run(&hook) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => report::fail(&error, false)
        };
    }
    let (cli, json, name) = parse_cli();
    let desktop = desktop_error_channel(&cli);
    let result = run(cli)
        .instrument(tracing::info_span!(
            "command",
            command = %name,
            run_id = %xenon::observe::run_id()
        ))
        .await;
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if desktop {
                xenon::notify::notify_error(&err);
            }
            report::fail(&err, json)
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
///
/// The triple carries the command, whether the invocation asked for a JSON
/// document, and the top-level command name the journal spans the run with:
/// a failure leaves through the channel the command answers with, so the
/// answer has to travel with the parsed command.
fn parse_cli() -> (Cli, bool, String) {
    let command = help::grouped(Cli::command());
    let matches = match command.try_get_matches() {
        Ok(matches) => matches,
        Err(error) => error.exit()
    };
    let json = wants_json(&matches);
    let name = matches
        .subcommand()
        .map_or(String::new(), |(name, _)| String::from(name));
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(error) => error.exit()
    };
    (cli, json, name)
}

/// Whether the parsed command line carries the `--json` flag anywhere.
///
/// The flag is defined per command, so the answer is read from the matches
/// instead of from the command tree: a command that gains the flag answers
/// here without a change anywhere else.
fn wants_json(matches: &ArgMatches) -> bool {
    let asked = matches
        .try_contains_id("json")
        .is_ok_and(|present| present && matches.get_flag("json"));
    asked
        || matches
            .subcommand()
            .is_some_and(|(_, child)| wants_json(child))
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
