// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Start the model as a child process and wait until it answers.

use std::{env::current_exe, path::Path};

use super::options::EngineOptions;
use crate::{
    cli::output::info,
    error::{AppError, AppResult},
    http::first_model_id,
    registry::models::ModelKey,
    server::{
        WaitEnded,
        crash_guard::{clear, record_failure},
        ready_timeout, wait_until_answers
    }
};

/// Start the model in the background.
///
/// # Arguments
///
/// * `target` — the model the child runs.
/// * `engine` — the engine options the child carries.
/// * `log_file` — the file the child output lands in.
///
/// # Returns
///
/// The started process, which the caller waits on to learn whether the start
/// is still alive.
///
/// # Errors
///
/// Returns an error when the process cannot be started.
pub fn spawn_start(
    target: ModelKey,
    engine: EngineOptions,
    log_file: &Path
) -> AppResult<std::process::Child> {
    let log_file_out = std::fs::File::create(log_file)?;
    let log_file_err = log_file_out.try_clone()?;
    let binary = current_exe()?;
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
    Ok(child)
}

/// Wait until the model answers, or report why it does not.
///
/// The liveness of the starter comes from `try_wait`, which costs no process
/// spawn and reaps the child when it exits.
///
/// # Arguments
///
/// * `child` — the process the start runs in.
///
/// # Errors
///
/// Returns an error when the model does not answer in time.
pub async fn wait_for_answer(
    target: ModelKey,
    registry: &crate::registry::models::ModelRegistry,
    port: u16,
    api_key: &str,
    child: &mut std::process::Child,
    log_file: &Path
) -> AppResult<()> {
    let timeout = ready_timeout();
    match wait_until_answers(port, api_key, timeout, || {
        matches!(child.try_wait(), Ok(None))
    })
    .await?
    {
        WaitEnded::Answered => {
            clear(target);
            let answer = first_model_id(port, api_key).await?;
            info(&format!(
                "Live: {} (switched to {})",
                answer.unwrap_or_else(|| target.to_string()),
                registry.label
            ));
            Ok(())
        }
        WaitEnded::StarterStopped => {
            record_failure(target);
            Err(AppError::Generic {
                message: format!(
                    "The start stopped before the model answered. Last lines:\n{}\nFull log: {}",
                    read_log_tail(log_file, 12),
                    log_file.display()
                )
            })
        }
        WaitEnded::TimedOut => Err(AppError::Generic {
            message: format!(
                "{label} did not answer within {secs}s. It is still coming up. Last lines:\n{tail}\nFull log: {log}",
                label = registry.label,
                secs = timeout.as_secs(),
                tail = read_log_tail(log_file, 12),
                log = log_file.display()
            )
        })
    }
}

/// The last lines of the child log, indented for the message body.
///
/// The log streams through a queue capped at the line count, so a long log
/// never lands in memory whole.
fn read_log_tail(path: &Path, lines: usize) -> String {
    use std::{
        collections::VecDeque,
        io::{BufRead, BufReader}
    };
    let Some(file) = std::fs::File::open(path).ok() else {
        return String::new();
    };
    let reader = BufReader::new(file);
    let mut tail: VecDeque<String> = VecDeque::new();
    for line in reader.lines().map_while(Result::ok) {
        tail.push_back(line);
        if tail.len() > lines {
            tail.pop_front();
        }
    }
    tail.iter()
        .map(|line| format!("  | {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}
