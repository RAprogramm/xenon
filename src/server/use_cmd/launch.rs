// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Start the model as a child process and wait until it answers.

use std::{env::current_exe, path::Path};

use crate::{
    cli::{args::server::EngineKnobs, output::info},
    error::{AppError, AppResult},
    http::first_model_id,
    server::{
        WaitEnded,
        crash_guard::{clear, record_failure},
        package_ready_timeout, ready_timeout, wait_until_answers, wait_until_serves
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
    target: &str,
    engine: EngineKnobs,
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
    tracing::info!(
        pid = child.id(),
        target = target,
        "the detached start spawns"
    );
    Ok(child)
}

/// Wait until the model answers, or report why it does not.
///
/// The liveness of the starter comes from `try_wait`, which costs no process
/// spawn and reaps the child when it exits.
///
/// A Loom program package answers as its own id, so the `package` wait asks
/// the port only and never drops below the compile floor of the first
/// start; a regular model keeps the completion probe and the plain ready
/// timeout.
///
/// # Arguments
///
/// * `child` — the process the start runs in.
/// * `package` — whether the start serves a Loom program package.
///
/// # Errors
///
/// Returns an error when the model does not answer in time.
pub async fn wait_for_answer(
    target: &str,
    label: &str,
    port: u16,
    api_key: &str,
    child: &mut std::process::Child,
    log_file: &Path,
    package: bool
) -> AppResult<()> {
    let timeout = if package {
        package_ready_timeout()
    } else {
        ready_timeout()
    };
    let alive = || matches!(child.try_wait(), Ok(None));
    let ended = if package {
        wait_until_serves(port, api_key, timeout, alive).await?
    } else {
        wait_until_answers(port, api_key, timeout, alive).await?
    };
    match ended {
        WaitEnded::Answered => {
            clear(target);
            let answer = first_model_id(port, api_key).await?;
            info(&format!(
                "Live: {} (switched to {label})",
                answer.unwrap_or_else(|| target.to_string())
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
