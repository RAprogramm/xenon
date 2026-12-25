// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What one voice command does: the talk loop until Ctrl-C, the one-shot
//! say, and the hear.

use super::{
    daemon::daemon,
    session::{HISTORY_TURNS, Session},
    text::{extract_thinking, stop_word}
};
use crate::{
    cli::output::{info, ok, warn, warn_line},
    config::Config,
    error::AppResult
};

/// What one voice command does.
#[derive(Debug, Clone)]
pub enum VoiceCommand {
    /// Record, transcribe, chat, and speak the reply, until Ctrl-C.
    Talk,
    /// Listen for the wake word; a turn starts after it.
    Daemon,
    /// Speak one text on the speaker.
    Say {
        /// The text to speak.
        text:  String,
        /// The preset voice the speech model renders with.
        voice: String
    },
    /// Record, transcribe, and print what it hears.
    Hear
}

/// Run one voice command.
///
/// # Errors
///
/// Returns an error when the server does not answer, the host misses the
/// audio devices, or a request fails.
pub async fn run(config: &Config, command: VoiceCommand) -> AppResult<()> {
    xenon_voice::install_warn(warn_line);
    match command {
        VoiceCommand::Talk => talk(config).await,
        VoiceCommand::Daemon => daemon(config).await,
        VoiceCommand::Say {
            text,
            voice
        } => say(config, &text, &voice).await,
        VoiceCommand::Hear => hear(config).await
    }
}

/// Record, transcribe, chat, and speak the reply, until Ctrl-C or a stop
/// word.
///
/// The conversation stays in memory for the loop's life, so the model
/// answers with the earlier turns in view.
async fn talk(config: &Config) -> AppResult<()> {
    let mut session = Session::prepare(config).await?;
    info("Talking. Press Ctrl-C to leave, or say stop.");
    let mut history: Vec<(String, String)> = Vec::new();
    loop {
        let heard = match session.listen().await {
            Ok(heard) => heard,
            Err(error) => {
                warn(&format!("The listening failed, I keep talking: {error}"));
                continue;
            }
        };
        if stop_word(&heard) {
            ok("Stopped.");
            return Ok(());
        }
        info(&format!("Heard: {heard}"));
        let (task, forced) = extract_thinking(&heard);
        let reply = match session.respond(&task, &history, forced).await {
            Ok(reply) => reply,
            Err(error) => {
                warn(&format!("The turn failed, I keep talking: {error}"));
                continue;
            }
        };
        history.push((heard, reply));
        history.truncate(HISTORY_TURNS);
    }
}

/// Speak one text on the speaker.
async fn say(config: &Config, text: &str, voice: &str) -> AppResult<()> {
    let session = Session::prepare(config).await?;
    session.speak(voice, text).await?;
    Ok(())
}

/// Record, transcribe, and print what it hears.
async fn hear(config: &Config) -> AppResult<()> {
    let session = Session::prepare(config).await?;
    let heard = session.listen().await?;
    ok(&format!("Heard: {heard}"));
    Ok(())
}
