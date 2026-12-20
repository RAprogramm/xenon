// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The voice command handler.

use crate::{
    cli::args::VoiceCommand,
    config::Config,
    error::AppResult,
    voice::{self, VoiceCommand as Action}
};

/// Run the voice command the caller chose; without one, the talk loop runs.
///
/// # Errors
///
/// Returns an error when the server does not answer, the host misses the
/// audio tools, or a request fails.
pub async fn run(config: &Config, command: Option<VoiceCommand>) -> AppResult<()> {
    let action = match command.unwrap_or(VoiceCommand::Talk) {
        VoiceCommand::Talk => Action::Talk,
        VoiceCommand::Daemon => Action::Daemon,
        VoiceCommand::Say {
            text,
            voice
        } => Action::Say {
            text,
            voice
        },
        VoiceCommand::Hear => Action::Hear
    };
    voice::run(config, action).await
}
