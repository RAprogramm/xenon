// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The commands that connect the surrounding tools to this server.

use crate::{
    cli::args::{HookKind, IntegrationsCmd, OpencodeAction},
    config::Config,
    error::AppResult,
    integrations::{
        claude::sync_claude_config,
        hook::run as run_gate,
        install::{install_all, status},
        opencode::sync_opencode_config
    }
};

/// Run the integration command the caller chose.
///
/// # Errors
///
/// Returns an error when the integration cannot be installed or written.
pub fn run(config: &Config, cmd: IntegrationsCmd) -> AppResult<()> {
    match cmd {
        IntegrationsCmd::Install => install_all(),
        IntegrationsCmd::Status => status(),
        IntegrationsCmd::Claude => {
            sync_claude_config(config)?;
            Ok(())
        }
        IntegrationsCmd::Opencode {
            action,
            model
        } => {
            let sync_action = match action {
                OpencodeAction::Sync | OpencodeAction::Use => {
                    crate::integrations::opencode::SyncAction::Sync
                }
                OpencodeAction::Remove => crate::integrations::opencode::SyncAction::Remove
            };
            sync_opencode_config(config, sync_action, model.as_deref())?;
            Ok(())
        }
    }
}

/// Run the prompt hook.
///
/// # Errors
///
/// Returns an error when the hook cannot read its input or run the gate.
pub fn hook(kind: &HookKind) -> AppResult<()> {
    match kind {
        HookKind::Claude => {
            if let Some(payload) = run_gate()? {
                println!("{payload}");
            }
            Ok(())
        }
    }
}
