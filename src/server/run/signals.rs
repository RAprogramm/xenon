// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Forward terminate and interrupt signals to the running container.

use std::sync::{Arc, Mutex};

/// The container process the signal handlers forward to, while it runs.
///
/// Dropping the guard clears the process id, so a signal that arrives after
/// the child was waited on cannot reach a pid the kernel gave to another
/// process.
pub struct SignalGuard(Arc<Mutex<Option<u32>>>);

impl Drop for SignalGuard {
    fn drop(&mut self) {
        if let Ok(mut held) = self.0.lock() {
            *held = None;
        }
    }
}

/// Send one signal to the container process and report a refusal.
///
/// # Arguments
///
/// * `pid` — the process the signal goes to.
/// * `flag` — the signal name `kill` takes, such as `TERM`.
pub fn forward_signal(pid: u32, flag: &str) {
    let signal = format!("-{flag}");
    match std::process::Command::new("kill")
        .args([&signal, &pid.to_string()])
        .status()
    {
        Ok(status) if status.success() => {}
        Ok(status) => crate::cli::output::warn(&format!(
            "The server did not take {flag} (exit {}); it may have stopped already.",
            status.code().unwrap_or(1)
        )),
        Err(error) => {
            crate::cli::output::warn(&format!("kill did not send {flag} to the server: {error}"));
        }
    }
}

/// Forward a terminate or interrupt signal to the container while it runs.
///
/// The guard clears the forwarded process id once the caller drops it, which
/// happens as soon as the child is waited on.
pub fn setup_signal_handlers(pid: u32) -> SignalGuard {
    use tokio::signal;

    let held = Arc::new(Mutex::new(Some(pid)));

    let term_held = held.clone();
    tokio::spawn(async move {
        if let Ok(mut stream) = signal::unix::signal(signal::unix::SignalKind::terminate()) {
            stream.recv().await;
            if let Ok(guard) = term_held.lock()
                && let Some(pid) = *guard
            {
                forward_signal(pid, "TERM");
            }
        }
    });

    let int_held = held.clone();
    tokio::spawn(async move {
        if signal::ctrl_c().await.is_ok()
            && let Ok(guard) = int_held.lock()
            && let Some(pid) = *guard
        {
            forward_signal(pid, "INT");
        }
    });

    SignalGuard(held)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forwarded_signal_stops_the_process() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        forward_signal(child.id(), "TERM");
        assert!(!child.wait().unwrap().success());
    }

    #[test]
    fn a_dropped_guard_holds_no_process() {
        let held = std::sync::Arc::new(std::sync::Mutex::new(Some(4321_u32)));
        let guard = SignalGuard(held.clone());
        drop(guard);
        assert!(held.lock().unwrap().is_none());
    }
}
