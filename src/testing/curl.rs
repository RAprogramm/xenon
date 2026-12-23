// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The curl stand-in.
//!
//! It answers like a server that is up: `/v1/models` gets a model list,
//! everything else succeeds. With `FAKE_CURL_FAIL=1` nothing answers, which is
//! how the timeout paths get tested.

use std::{env, fs::read_to_string, process::ExitCode};

/// Run the stand-in as the program it stands in for.
pub fn run() -> ExitCode {
    if env::var("FAKE_CURL_FAIL").as_deref() == Ok("1") {
        return ExitCode::from(22);
    }
    answer()
}

/// Answer the request the caller made.
fn answer() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let joined = arguments.join(" ");
    if joined.contains("/v1/models") {
        let ids = env::var("FAKE_MODELS").unwrap_or_else(|_| "fake-halogen-model".to_string());
        let entries: Vec<String> = ids
            .split(',')
            .map(|id| format!("{{\"id\":\"{id}\"}}"))
            .collect();
        println!("{{\"data\":[{}]}}", entries.join(","));
    }
    if joined.contains("/health") {
        let model = env::var("FAKE_HEALTH").unwrap_or_else(|_| "fake-halogen-model".to_string());
        println!("{{\"model\":\"{model}\"}}");
    }
    if let Ok(tree) = env::var("FAKE_TREE_FILE")
        && joined.contains("huggingface.co")
        && let Ok(content) = read_to_string(tree)
    {
        print!("{content}");
    }
    ExitCode::SUCCESS
}
