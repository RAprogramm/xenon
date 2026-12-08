// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! CLI entry point for the `hfs` binary.

use std::io::Write;
use std::process::ExitCode;

use clap::Parser;

use hfs::cli::args::Cli;
use hfs::cli::main::run;

#[tokio::main]
async fn main() -> ExitCode {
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
            let _ = writeln!(std::io::stderr(), "Error: {err}");
            ExitCode::FAILURE
        }
    }
}
