// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The arguments the data commands share: the `--json` flag and the cuts a
//! list document takes.
//!
//! The flags live in one struct each and are flattened into every command
//! that answers with data, so the help names the flag on the command that
//! prints it and on no other.

use clap::Args;

/// The shared `--json` flag of the commands that produce data.
///
/// The flag prints one JSON document on stdout and nothing else; the
/// warnings, the hints, and the progress go to stderr.
#[derive(Args, Debug, Clone, Copy, Default)]
pub struct JsonOut {
    /// Print one JSON document instead of the report.
    #[arg(long)]
    pub json: bool
}

/// The shared `--limit` flag of the list commands.
///
/// The limit cuts the items of the document; the total still reports the
/// whole list, so a consumer can tell a complete list from a cut one.
#[derive(Args, Debug, Clone, Copy, Default)]
pub struct LimitArgs {
    /// Cut the items to the first N rows; the total still reports the whole
    /// list.
    #[arg(long, value_name = "N", requires = "json")]
    pub limit: Option<usize>
}

/// The shared `--fields` flag of the list commands whose fields are known.
///
/// The fields keep only the named keys of every item; an unknown field is
/// refused with the list of the valid ones.
#[derive(Args, Debug, Clone, Default)]
pub struct FieldsArgs {
    /// Keep only these fields of each item, as a comma-separated list.
    #[arg(long, value_name = "FIELDS", value_delimiter = ',', requires = "json")]
    pub fields: Vec<String>
}
