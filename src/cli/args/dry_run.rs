// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `--dry-run` flag the commands that change the machine share.
//!
//! The flag lives in one struct and is flattened into every command that
//! would touch the machine, so the help names it on the command that changes
//! something and on no other.

use clap::Args;

/// The shared `--dry-run` flag of the commands that change the machine.
///
/// A dry run prints what the command would change and changes none of it: no
/// model folder, no settings write, no catalog entry, no state file, no pull,
/// no deletion. It puts no question either, because there is nothing to
/// confirm — `--yes` beside it leaves the description as it is, and
/// `--no-input` does not block it.
///
/// `--plan` is this flag under the name it carried before, kept as a hidden
/// alias on purpose: the snippets and the plugin command docs already tell
/// people to write it, and a rename that breaks them is not an improvement.
#[derive(Args, Debug, Clone, Copy, Default)]
pub struct DryRun {
    /// Print what would change and change nothing.
    #[arg(long, alias = "plan")]
    pub dry_run: bool
}
