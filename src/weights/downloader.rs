// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The weights downloader — the ladder of download methods.

pub(crate) mod curl;
mod ladder;
mod tools;

pub use ladder::{
    DownloadResult, ProgressCallback, download_repo, download_weights, report_download
};
