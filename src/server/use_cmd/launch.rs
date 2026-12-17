// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Start the model as a child process and wait until it answers.

use std::path::Path;

use super::options::EngineOptions;
use crate::{
    cli::output::info,
    error::{AppError, AppResult},
    registry::models::ModelKey,
    server::{WaitEnded, detached_alive, ready_timeout, wait_until_answers}
};

/// Start the model in the background.
///
/// # Arguments
///
/// * `target` — the model the child runs.
/// * `engine` — the engine options the child carries.
/// * `log_file` — the file the child output lands in.
///
/// # Errors
///
/// Returns an error when the process cannot be started.
pub fn spawn_start(target: ModelKey, engine: EngineOptions, log_file: &Path) -> AppResult<u32> {
    let log_file_out = std::fs::File::create(log_file)?;
    let log_file_err = log_file_out.try_clone()?;
    let binary = std::env::current_exe()?;
    let mut arguments = vec![
        "model".to_string(),
        "use".to_string(),
        target.to_string(),
        "--detach".to_string(),
    ];
    if engine.log {
        arguments.push("--log".to_string());
    }
    if engine.lowvram {
        arguments.push("--lowvram".to_string());
    }
    let child = std::process::Command::new(binary)
        .args(&arguments)
        .stdout(std::process::Stdio::from(log_file_out))
        .stderr(std::process::Stdio::from(log_file_err))
        .spawn()?;

    Ok(child.id())
}

/// Wait until the model answers, or report why it does not.
///
/// # Errors
///
/// Returns an error when the model does not answer in time.
pub async fn wait_for_answer(
    target: ModelKey,
    registry: &crate::registry::models::ModelRegistry,
    port: u16,
    api_key: &str,
    pid: u32,
    log_file: &Path
) -> AppResult<()> {
    let timeout = ready_timeout();

    match wait_until_answers(port, api_key, timeout, || detached_alive(pid)).await? {
        WaitEnded::Answered => {
            let answer = server_first_model(port, api_key).await?;
            info(&format!(
                "Live: {} (switched to {})",
                answer.unwrap_or_else(|| target.to_string()),
                registry.label
            ));
            Ok(())
        }
        WaitEnded::StarterStopped => Err(AppError::Generic {
            message: format!(
                "The start stopped before the model answered. Last lines:\n{}\nFull log: {}",
                read_log_tail(log_file, 12),
                log_file.display()
            )
        }),
        WaitEnded::TimedOut => Err(AppError::Generic {
            message: format!(
                "{} did not answer within {}s. It is still coming up. Last lines:\n{}\nFull log: {}",
                registry.label,
                timeout.as_secs(),
                read_log_tail(log_file, 12),
                log_file.display()
            )
        })
    }
}

/// The first model the server reports once it answers.
async fn server_first_model(port: u16, api_key: &str) -> AppResult<Option<String>> {
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let client = crate::http::client()?;
    let response = crate::http::get(&client, &url, api_key).await?;
    if !response.status().is_success() {
        return Ok(None);
    }

    let json: serde_json::Value = response.json().await?;
    Ok(json
        .get("data")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|m| m.get("id"))
        .and_then(|v| v.as_str())
        .map(String::from))
}

/// The last lines of the child log, indented for the message body.
fn read_log_tail(path: &Path, lines: usize) -> String {
    use std::io::{BufRead, BufReader};
    let Some(file) = std::fs::File::open(path).ok() else {
        return String::new();
    };

    let reader = BufReader::new(file);
    let lines_vec: Vec<_> = reader.lines().map_while(Result::ok).collect();
    let mut result = Vec::new();
    for line in lines_vec.into_iter().rev().take(lines) {
        result.push(format!("  | {line}"));
    }
    result.reverse();
    result.join("\n")
}
