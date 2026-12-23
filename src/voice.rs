// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The voice loop: the microphone in, the speaker out, the Flash model
//! between.
//!
//! The speech models serve on the NPU beside the Flash model, behind the
//! same port: a recording goes to `/v1/audio/transcriptions`, a reply goes
//! out through `/v1/audio/speech`, streamed into the player as it is made.
//! The recording ends on silence, the way a listener would; the devices
//! are captured and played in the process, by [`audio`].

use std::{fs::read, time::Duration};

/// The voice I/O refusal becomes the error the crate returns.
impl From<xenon_voice::AppError> for AppError {
    fn from(source: xenon_voice::AppError) -> Self {
        Self::Generic {
            message: source.to_string()
        }
    }
}

use crate::{
    cli::output::warn,
    config::{fields::try_set_all, loader::rewrite_config_key}
};
pub mod agent;

use tokio::task::JoinHandle;
use xenon_voice::{audio, duplex};

use crate::{
    cli::output::{info, ok},
    config::Config,
    error::{AppError, AppResult},
    http::{MULTIPART_BOUNDARY, client_with_timeout, get, multipart}
};

mod session;
mod text;

use session::{HISTORY_TURNS, Session};
use text::{extract_thinking, heard_is_own_voice, stop_word, strip_wake_word};

/// How long a chat reply may take.
const CHAT_TIMEOUT: Duration = Duration::from_secs(300);

/// The timeout the agent loop's chat calls take.
pub(super) const fn chat_timeout() -> Duration {
    CHAT_TIMEOUT
}

/// The timeout the decider's routing call takes.
pub(super) const fn decide_timeout() -> Duration {
    Duration::from_secs(30)
}

/// The timeout one web search takes.
pub(super) const fn web_timeout() -> Duration {
    Duration::from_secs(30)
}

/// The timeout one picture render takes.
pub(super) const fn image_timeout() -> Duration {
    Duration::from_secs(300)
}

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
    xenon_voice::install_warn(warn);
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

/// The value of a blocking task once it returns, naming the task when the
/// join fails.
///
/// # Errors
///
/// Returns an error when the task panicked or was cancelled.
async fn joined<T>(task: JoinHandle<T>, name: &str) -> AppResult<T> {
    task.await.map_err(|error| AppError::Generic {
        message: format!("The {name} failed: {error}")
    })
}

/// The sequence number of the kept diagnostic recordings: the clock's
/// nanoseconds can read the same twice in one process, and the rename then
/// replaces one kept recording with the other.
static KEPT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The little-endian i16 samples a TTS chunk carries.
fn pcm_of(chunk: &[u8]) -> Vec<i16> {
    let pairs = chunk.len() / 2;
    (0..pairs)
        .map(|index| {
            let byte = index * 2;
            i16::from_le_bytes([chunk[byte], chunk[byte + 1]])
        })
        .collect()
}

/// Save the switched voice into the configuration, so a restart keeps it.
///
/// # Arguments
///
/// * `path` — the settings file the change lands in.
/// * `voice` — the preset the user asked for.
///
/// # Errors
///
/// Returns an error when the file cannot be read or written.
fn persist_voice(path: &std::path::Path, voice: &str) -> AppResult<()> {
    let mut config = Config::load_ignoring_unknown_keys(path)?;
    if !try_set_all(&mut config, "VOICE", voice, &path.display().to_string())? {
        return Err(AppError::Generic {
            message: format!("VOICE names no setting: {voice}")
        });
    }
    rewrite_config_key(path, "VOICE", voice)?;
    Ok(())
}

/// Read the recording and wrap it into the multipart body the server
/// takes; a set language rides as its own field.
fn build_multipart(
    model: &str,
    recording: &std::path::Path,
    language: &str
) -> AppResult<Vec<u8>> {
    let content = read(recording)?;
    let mut body = multipart("model", model, "audio.wav", "audio/wav", &content);
    if !language.is_empty() {
        body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"language\"\r\n\r\n{language}\r\n")
                .as_bytes()
        );
        body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}--\r\n").as_bytes());
    }
    Ok(body)
}

/// POST JSON with the bearer key.
async fn post(
    client: &reqwest::Client,
    url: &str,
    api_key: &str,
    body: &serde_json::Value
) -> AppResult<reqwest::Response> {
    let mut request = client.post(url);
    if !api_key.is_empty() {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }
    Ok(request.json(body).send().await?)
}

/// The always-on daemon: the wake word starts every turn.
///
/// The capture stream lives for the whole daemon; the state machine moves
/// between the wake listening and the turn pipeline without reopening
/// devices. Say «стоп» inside a turn and the daemon ends.
async fn daemon(config: &Config) -> AppResult<()> {
    let mut session = Session::prepare(config).await?;
    let wake_word = config
        .get_string("WAKE_WORD", "WAKE_WORD", "xenon")
        .trim()
        .to_lowercase();
    let sleep_secs = config.get("VOICE_SLEEP_SECS", "VOICE_SLEEP_SECS", 60);
    info(&format!(
        "Daemon on. Address me: {wake_word}, then the task; «стоп» ends."
    ));
    info(&format!(
        "Microphone: {}. Speaker: {}.",
        audio::device_name(&session.mic),
        session.speaker
    ));
    let follow_up_secs = config.get("FOLLOW_UP_SECS", "FOLLOW_UP_SECS", 0);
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

/// The ids the server lists, empty when the answer does not parse.
async fn listed_models(port: u16, api_key: &str) -> Vec<String> {
    let Ok(client) = client_with_timeout(Duration::from_secs(5)) else {
        return Vec::new();
    };
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let Ok(response) = get(&client, &url, api_key).await else {
        return Vec::new();
    };
    let Ok(payload) = response.json::<serde_json::Value>().await else {
        return Vec::new();
    };
    let Some(models) = payload.get("data").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    models
        .iter()
        .filter_map(|model| model.get("id").and_then(serde_json::Value::as_str))
        .map(String::from)
        .collect()
}

/// The first of the wanted models the server lists.
fn pick_model(listed: &[String], wanted: &[&str]) -> Option<String> {
    wanted
        .iter()
        .find(|name| listed.iter().any(|id| id == *name))
        .map(|name| (*name).to_string())
}

/// Whether the id names one of the models the NPU serves.
fn speech_model(id: &str) -> bool {
    session::ASR_MODELS.contains(&id) || session::TTS_MODELS.contains(&id)
}

/// The error for a speech kind no listed model serves.
fn missing_model(name: &str) -> AppError {
    AppError::Generic {
        message: format!(
            "{name} is not served. Add it: xenon config set HALOGEN_NPU_MODELS ...,{name} — then restart the model"
        )
    }
}
