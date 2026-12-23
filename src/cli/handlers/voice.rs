// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The voice command handler.

use crate::{cli::args::VoiceCommand, config::Config, error::AppResult};

/// Run the voice command the caller chose; without one, the talk loop runs.
///
/// # Errors
///
/// Returns an error when the server does not answer, the host misses the
/// audio tools, or a request fails.
#[cfg(feature = "voice")]
pub async fn run(config: &Config, command: Option<VoiceCommand>) -> AppResult<()> {
    use crate::voice::{VoiceCommand as Action, run as voice_run};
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
    voice_run(config, action).await
}

/// The voice command on a binary built without the voice feature.
#[cfg(not(feature = "voice"))]
pub async fn run(_config: &Config, _command: Option<VoiceCommand>) -> AppResult<()> {
    use crate::cli::output::info;
    info("This binary is built without voice. Rebuild with: cargo build --features voice");
    Ok(())
}
