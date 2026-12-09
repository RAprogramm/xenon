// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that connect the surrounding tools to this server.

use crate::{
    cli::args::{HookKind, IntegrationsCmd, OpencodeAction},
    config::Config,
    error::AppResult
};

/// Run the integration command the caller chose.
///
/// # Errors
///
/// Returns an error when the integration cannot be installed or written.
pub fn run(config: &Config, cmd: IntegrationsCmd) -> AppResult<()> {
    match cmd {
        IntegrationsCmd::Install => crate::integrations::install::install_all(),
        IntegrationsCmd::Status => crate::integrations::install::status(),
        IntegrationsCmd::Claude => {
            let root = crate::integrations::install::recorded_repo_root();
            crate::integrations::claude::write_claude_config(config, root.as_deref())?;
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
            crate::integrations::opencode::sync_opencode_config(
                config,
                sync_action,
                model.as_deref()
            )?;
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
        HookKind::Claude => crate::integrations::hook::run()
    }
}
