// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The always-on daemon: the wake word starts every turn, the dialogue
//! stays open across turns, and a person talking over the reply becomes
//! the next one.

use std::time::Duration;

use xenon_voice::{audio, duplex};

use super::{
    session::{HISTORY_TURNS, Session},
    text::{extract_thinking, heard_is_own_voice, stop_word, strip_wake_word}
};
use crate::{
    cli::output::{info, ok, warn},
    config::Config,
    error::{AppError, AppResult}
};

/// The always-on daemon: the wake word starts every turn.
///
/// The capture stream lives for the whole daemon; the state machine moves
/// between the wake listening and the turn pipeline without reopening
/// devices. Say «стоп» inside a turn and the daemon ends.
pub(super) async fn daemon(config: &Config) -> AppResult<()> {
    let mut session = Session::prepare(config).await?;
    let wake_word = config
        .resolved_string("WAKE_WORD", "WAKE_WORD", "xenon")
        .trim()
        .to_lowercase();
    let sleep_secs = config.resolved_value("VOICE_SLEEP_SECS", "VOICE_SLEEP_SECS", 60);
    info(&format!(
        "Daemon on. Address me: {wake_word}, then the task; «стоп» ends."
    ));
    info(&format!(
        "Microphone: {}. Speaker: {}.",
        audio::device_name(&session.mic),
        session.speaker
    ));
    let follow_up_secs = config.resolved_value("FOLLOW_UP_SECS", "FOLLOW_UP_SECS", 0);
    let mut listener =
        match duplex::start(&session.mic, session.min_record_ms, session.end_silence_ms) {
            Ok(listener) => listener,
            Err(error) => {
                return Err(AppError::Generic {
                    message: format!("The listener failed to start: {error}")
                });
            }
        };
    session.links = Some(listener.links());
    let mut history: Vec<(String, String)> = Vec::new();
    let mut dialogue = false;
    loop {
        let wait = match dialogue {
            true if follow_up_secs > 0 => Some(Duration::from_secs(follow_up_secs)),
            true => Some(Duration::from_secs(sleep_secs.max(1))),
            false => None
        };
        let recording = match listener.turn(wait) {
            Ok(Some(recording)) => recording,
            Ok(None) => {
                info("Asleep. Call me by name to wake me.");
                dialogue = false;
                continue;
            }
            Err(error) => {
                warn(&format!("The listener stopped: {error}"));
                return Err(error.into());
            }
        };
        let command = match heard_turn(&session, &recording, &wake_word, dialogue).await {
            Ok(Some(command)) => command,
            Ok(None) => continue,
            Err(error) => {
                warn(&format!("The turn failed, I keep listening: {error}"));
                continue;
            }
        };
        dialogue = true;
        if command.is_empty() {
            info("Listening.");
            let voice = session.voice.clone();
            session.speak(&voice, "Слушаю").await?;
            continue;
        }
        let mut turn = command;
        loop {
            if stop_word(&turn) {
                ok("Daemon stopped.");
                return Ok(());
            }
            match answer_turn(&mut session, &mut listener, &mut history, &turn).await {
                Ok(Some(over)) => turn = over,
                Ok(None) => {
                    listener.set_mode(duplex::IDLE);
                    if follow_up_secs == 0 {
                        info(
                            "Speak anytime without the wake word; a minute of silence puts me to \
                             sleep."
                        );
                    } else {
                        info(&format!(
                            "Speak within {follow_up_secs} s without the wake word."
                        ));
                    }
                    break;
                }
                Err(error) => {
                    warn(&format!("The turn failed, I keep listening: {error}"));
                    listener.set_mode(duplex::IDLE);
                    break;
                }
            }
        }
    }
}

/// Transcribe one captured recording and gate it by the wake word.
///
/// A recording with no speech in it reads as no command; a recording
/// that mirrors the assistant's own recent sentences is its voice
/// coming back, never a request; while the dialogue is open, every
/// turn is addressed, and while it sleeps only the wake word opens it.
async fn heard_turn(
    session: &Session,
    recording: &audio::Recording,
    wake_word: &str,
    dialogue: bool
) -> AppResult<Option<String>> {
    let heard = session.transcribe_samples(recording).await?;
    if heard.is_empty() {
        warn("The turn is dropped: the recording carried no recognizable speech.");
        return Ok(None);
    }
    let spoken: Vec<String> = session
        .own_voice
        .lock()
        .map_or_else(|_| Vec::new(), |recent| recent.iter().cloned().collect());
    if heard_is_own_voice(&spoken, &heard) {
        warn("The turn is dropped: that was my own voice coming back.");
        return Ok(None);
    }
    if dialogue {
        return Ok(Some(heard));
    }
    let Some(command) = strip_wake_word(&heard, wake_word) else {
        return Ok(None);
    };
    Ok(Some(if command.is_empty() { heard } else { command }))
}

/// Answer one spoken turn and hand back the words said over the reply.
///
/// The model works in [`duplex::PROCESSING`], the reply streams in
/// [`duplex::SPEAKING`], and a person talking over becomes the next
/// turn; a failed turn leaves the dialogue open.
async fn answer_turn(
    session: &mut Session,
    listener: &mut duplex::Listener,
    history: &mut Vec<(String, String)>,
    turn: &str
) -> AppResult<Option<String>> {
    info(&format!("Heard: {turn}"));
    let (task, forced) = extract_thinking(turn);
    let task = if task.is_empty() {
        turn.to_string()
    } else {
        task
    };
    listener.set_mode(duplex::PROCESSING);
    let turn_began = std::time::Instant::now();
    let reply = match session.respond(&task, history, forced).await {
        Ok(reply) => reply,
        Err(error) => {
            warn(&format!("The turn failed, I keep listening: {error}"));
            listener.set_mode(duplex::IDLE);
            return Ok(None);
        }
    };
    info(&format!(
        "Reply in {:.1} s.",
        turn_began.elapsed().as_secs_f32()
    ));
    history.push((turn.to_string(), reply));
    history.truncate(HISTORY_TURNS);
    match listener.try_turn() {
        Some(captured) => match session.transcribe_samples(&captured).await {
            Ok(over) if !over.is_empty() => {
                info("Interrupted — the words over the reply are the next turn.");
                Ok(Some(over))
            }
            Ok(_) => Ok(None),
            Err(error) => {
                warn(&format!("The interruption failed to transcribe: {error}"));
                Ok(None)
            }
        },
        None => Ok(None)
    }
}
