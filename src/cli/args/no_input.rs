// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `--no-input` flag the commands that can ask share.
//!
//! The flag lives in one struct and is flattened into every command that puts
//! a question to the user, so the help names it on the command that asks it
//! and on no other.

use clap::Args;

/// The shared `--no-input` flag of the commands that ask.
///
/// The flag turns the questions off for the run: a command that would ask
/// fails instead of taking the default answer, and `--yes` is the flag that
/// lets it through.
#[derive(Args, Debug, Clone, Copy, Default)]
pub struct NoInput {
    /// Refuse the questions instead of answering them with a default;
    /// `--yes` is the answer that lets the command through.
    #[arg(long)]
    pub no_input: bool
}
