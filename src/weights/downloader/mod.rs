// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The weights downloader — the ladder of download methods.

mod curl;
mod ladder;
mod tools;

pub use curl::download_single_file;
pub use ladder::{DownloadResult, ProgressCallback, download_repo, download_weights};
