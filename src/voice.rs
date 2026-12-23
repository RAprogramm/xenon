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

use std::{
    collections::VecDeque,
    fs::{create_dir_all, read, remove_file, rename},
    sync::{Mutex, mpsc::sync_channel}
};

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
    config::{fields::try_set_all, loader::rewrite_config_key, source_path},
    server::{trim_kept_recordings, voice_kept_dir}
};
pub mod agent;

use std::time::Duration;

use tokio::task::{JoinHandle, spawn_blocking};
use xenon_voice::{audio, duplex};

use crate::{
    cli::output::{info, ok},
    config::Config,
    error::{AppError, AppResult},
    http::{MULTIPART_BOUNDARY, client_with_timeout, get, multipart, multipart_post},
    server::server_answers
};

mod text;

use text::{
    ReplyFold, chat_delta, extract_thinking, filler, heard_is_own_voice, remember, speech_text,
    stop_word, strip_wake_word
};

/// The speech-to-text model the server serves, in the order preferred.
const ASR_MODELS: &[&str] = &["qwen3-asr-0.6b", "qwen3-asr-1.7b"];

/// The text-to-speech model the server serves, in the order preferred.
const TTS_MODELS: &[&str] = &["qwen3-tts-0.6b-customvoice", "qwen3-tts-1.7b-customvoice"];

/// How many recordings that carried no speech stay on disk for diagnosis.
const KEPT_RECORDINGS: usize = 5;

/// How long a transcription may take.
const TRANSCRIBE_TIMEOUT: Duration = Duration::from_secs(120);

/// The sample rate the speech-to-text model reads; the recording folds
/// down to it before the upload.
const ASR_RATE: u32 = 16_000;

/// The longest one upload runs; a longer recording is transcribed in
/// chunks, so the engine's body limit never trips.
const UPLOAD_CHUNK_SECS: u64 = 180;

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

/// How long a speech render may take.
const SPEECH_TIMEOUT: Duration = Duration::from_secs(120);

/// The most a single stream line may hold before it is dropped: an SSE
/// line ends on a newline, so a line past this is a broken stream.
const STREAM_LINE_CAP: usize = 64 * 1024;

/// The turns of the conversation the model sees, oldest dropped first.
const HISTORY_TURNS: usize = 10;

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

/// Everything one session needs: the server, the models, the speaking
/// voice, and the work directory the audio lands in.
struct Session {
    pub(super) port:    u16,
    pub(super) api_key: String,
    asr:                String,
    tts:                String,
    pub(super) chat_id: String,
    pub(super) voice:   String,
    end_silence_ms:     u64,
    min_record_ms:      u64,
    turns:              usize,
    barge:              bool,
    barge_delay_ms:     u64,
    mic:                xenon_voice::InputDevice,
    speaker:            String,
    source:             std::path::PathBuf,
    links:              Option<duplex::Links>,
    asr_language:       String,

    /// The scratch folder the audio lands in. It goes with the session, so
    /// a run leaves nothing behind in the system's temporary folder; a
    /// recording kept for diagnosis already lives in the state folder.
    scratch: tempfile::TempDir,

    own_voice: Mutex<VecDeque<String>>
}

impl Session {
    /// Check the server, resolve the models, and make the work directory.
    ///
    /// The chat model is the first non-speech id the server lists; the
    /// speech models are picked from the same list, so a machine that
    /// serves the 1.7B sizes gets those.
    ///
    /// # Notes
    ///
    /// - Two sessions run side by side, so the scratch folder takes a unique
    ///   name; the shared process id alone is not enough.
    async fn prepare(config: &Config) -> AppResult<Self> {
        let port = config.server_port();
        let api_key = config.api_key_or_empty();
        if !server_answers(port, &api_key).await? {
            return Err(AppError::Generic {
                message: "The server is not running. Start it: xenon start".to_string()
            });
        }
        let mic = audio::input_device_for(&config.get_string(
            "VOICE_INPUT_DEVICE",
            "VOICE_INPUT_DEVICE",
            ""
        ))?;
        let speaker_name = audio::output_name_for(&config.get_string(
            "VOICE_OUTPUT_DEVICE",
            "VOICE_OUTPUT_DEVICE",
            ""
        ))?;
        let listed = listed_models(port, &api_key).await;
        let session = Self {
            port,
            api_key,
            asr: pick_model(&listed, ASR_MODELS).ok_or_else(|| missing_model(ASR_MODELS[0]))?,
            tts: pick_model(&listed, TTS_MODELS).ok_or_else(|| missing_model(TTS_MODELS[0]))?,
            scratch: tempfile::TempDir::new()?,
            chat_id: listed
                .iter()
                .find(|id| !speech_model(id))
                .cloned()
                .unwrap_or_else(|| "halogen-flash".to_string()),
            voice: config
                .get_string("VOICE", "VOICE", "serena")
                .trim()
                .to_lowercase(),
            end_silence_ms: config.get("VOICE_SILENCE_MS", "VOICE_SILENCE_MS", 600),
            min_record_ms: config.get("VOICE_MIN_RECORD_MS", "VOICE_MIN_RECORD_MS", 1_200),
            turns: 0,
            barge: config.get("BARGE_IN", "BARGE_IN", false),
            barge_delay_ms: config.get("BARGE_DELAY_MS", "BARGE_DELAY_MS", 180),
            mic: mic.clone(),
            speaker: speaker_name,
            source: source_path(),
            links: None,
            asr_language: config
                .get_string("ASR_LANGUAGE", "ASR_LANGUAGE", "")
                .trim()
                .to_string(),
            own_voice: Mutex::new(VecDeque::new())
        };
        Ok(session)
    }

    /// Answer one spoken request: the decider routes it, the tool loop or
    /// the plain reply answers it, the answer is spoken, and the voice
    /// switch is kept for the turns that follow.
    ///
    /// The plain reply is spoken sentence by sentence while the model is
    /// still writing it; the tool answer, whole in hand, is spoken after
    /// the voice switch.
    ///
    /// # Errors
    ///
    /// Returns an error when a request to the server fails.
    async fn respond(
        &mut self,
        heard: &str,
        history: &[(String, String)],
        forced: bool
    ) -> AppResult<String> {
        let (tool, auto_think) = agent::route(self.port, &self.api_key, heard).await;
        let think = forced || auto_think;
        let mut streamed = false;
        let outcome = if tool {
            agent::respond(
                self.port,
                &self.api_key,
                &self.chat_id,
                &self.voice,
                heard,
                history
            )
            .await?
        } else {
            if think {
                let voice = self.voice.clone();
                self.speak(&voice, filler(self.turns)).await?;
            }
            self.turns += 1;
            streamed = true;
            agent::Outcome {
                text:  self.speak_reply(heard, history, think).await?,
                voice: self.voice.clone()
            }
        };
        let previous = self.voice.clone();
        self.voice = outcome.voice;
        if self.voice != previous {
            let saved = persist_voice(&self.source, &self.voice);
            match saved {
                Ok(()) => {}
                Err(error) => {
                    warn(&format!("The voice switch did not save: {error}"));
                }
            }
        }
        if !streamed {
            self.speak(&self.voice, &outcome.text).await?;
        }
        Ok(outcome.text)
    }

    /// Record until the voice falls silent, transcribe, return the text.
    ///
    /// A desktop notification with the system sound marks the moment to
    /// speak — the channel the machine already has, no tone generation.
    async fn listen(&self) -> AppResult<String> {
        let recording = self.scratch.path().join("recording.wav");
        let _ = notify_rust::Notification::new()
            .summary("Xenon")
            .body("Говорите — запись началась.")
            .sound_name("message-new-instant")
            .show();
        info("Listening... speak after the notification; silence ends the turn.");
        let silence = self.end_silence_ms;
        let floor_ms = self.min_record_ms;
        let mic = self.mic.clone();
        let began = std::time::Instant::now();
        let recorded = joined(
            spawn_blocking(move || audio::record_turn(&mic, None, silence, floor_ms)),
            "recording task"
        )
        .await??;
        let recorded = recorded.ok_or_else(|| AppError::Generic {
            message: "The recording ended before any speech.".to_string()
        })?;
        let peak = recorded
            .samples
            .iter()
            .map(|sample| sample.abs())
            .max()
            .unwrap_or(0);
        if peak < 200 {
            warn(&format!(
                "The recording is almost silent (peak {peak} of 32768) — check the microphone input."
            ));
        }
        audio::write_wav(&recording, &recorded)?;
        let transcribe_began = std::time::Instant::now();
        let transcript = self.transcribe(&recording).await?;
        let transcribe_secs = transcribe_began.elapsed().as_secs_f32();
        let recorded_secs = began.elapsed().as_secs_f32().max(transcribe_secs) - transcribe_secs;
        info(&format!(
            "Recorded {recorded_secs:.1} s, transcribed in {transcribe_secs:.1} s."
        ));
        if transcript.is_empty() {
            let seconds =
                recorded.samples.len() / usize::try_from(recorded.sample_rate).unwrap_or(1);
            let kept_dir = voice_kept_dir();
            let _ = create_dir_all(&kept_dir);
            let kept = kept_dir.join(format!(
                "failed-{}-{}.wav",
                std::process::id(),
                KEPT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            let _ = rename(&recording, &kept);
            let _ = trim_kept_recordings(&kept_dir, KEPT_RECORDINGS);
            warn(&format!(
                "The recording carried no recognizable speech (peak {peak}, {seconds} s, \
                 {} Hz). Kept for diagnosis: {}",
                recorded.sample_rate,
                kept.display()
            ));
        } else {
            let _ = remove_file(&recording);
        }
        Ok(transcript)
    }

    /// Transcribe captured samples: the speech a person spoke over the
    /// assistant's own reply.
    ///
    /// # Errors
    ///
    /// Returns an error when the file or the transcription fails.
    async fn transcribe_samples(&self, captured: &audio::Recording) -> AppResult<String> {
        let path = self.scratch.path().join("interrupted.wav");
        audio::write_wav(&path, captured)?;
        let transcript = self.transcribe(&path).await?;
        let _ = remove_file(&path);
        Ok(transcript)
    }

    /// Send the recording to the speech-to-text model.
    ///
    /// The recording folds to [`ASR_RATE`] first, so the upload is three
    /// times lighter, and a long recording is transcribed in
    /// [`UPLOAD_CHUNK_SECS`] pieces, so the engine's body limit never
    /// trips; the pieces join with a space.
    async fn transcribe(&self, recording: &std::path::Path) -> AppResult<String> {
        let recorded = audio::read_wav(recording)?;
        let folded = audio::resample(&recorded.samples, recorded.sample_rate, ASR_RATE)?;
        let chunk_samples =
            usize::try_from(u64::from(ASR_RATE) * UPLOAD_CHUNK_SECS).map_err(|_| {
                AppError::Generic {
                    message: "The recording exceeds the upload chunk size the platform can hold."
                        .to_string()
                }
            })?;
        let mut parts: Vec<String> = Vec::new();
        for (index, chunk) in folded.chunks(chunk_samples).enumerate() {
            let path = self.scratch.path().join(format!("upload-{index}.wav"));
            audio::write_wav(
                &path,
                &audio::Recording {
                    samples:     chunk.to_vec(),
                    sample_rate: ASR_RATE
                }
            )?;
            let text = self.upload(&path).await?;
            let _ = remove_file(&path);
            if !text.is_empty() {
                parts.push(text);
            }
        }
        Ok(parts.join(" "))
    }

    /// Upload one WAV file to the speech-to-text model.
    async fn upload(&self, recording: &std::path::Path) -> AppResult<String> {
        let client = client_with_timeout(TRANSCRIBE_TIMEOUT)?;
        let url = format!("http://127.0.0.1:{}/v1/audio/transcriptions", self.port);
        let body = build_multipart(&self.asr, recording, &self.asr_language)?;
        let request = multipart_post(&client, &url, body, &self.api_key);
        let response = request.send().await?;
        let payload: serde_json::Value = response.error_for_status()?.json().await?;
        Ok(payload
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string())
    }

    /// The chat request body: the earlier turns in view, the thinking flag,
    /// and whether the answer streams.
    fn chat_body(
        &self,
        heard: &str,
        history: &[(String, String)],
        think: bool,
        stream: bool
    ) -> serde_json::Value {
        let mut messages = Vec::new();
        for (heard, reply) in history {
            messages.push(serde_json::json!({"role": "user", "content": heard}));
            messages.push(serde_json::json!({"role": "assistant", "content": reply}));
        }
        messages.push(serde_json::json!({"role": "user", "content": heard}));
        serde_json::json!({
            "model": self.chat_id,
            "messages": messages,
            "max_tokens": if think { 4096 } else { 2048 },
            "chat_template_kwargs": {"enable_thinking": think},
            "stream": stream
        })
    }

    /// Ask the model and speak the reply as it arrives, a sentence at a
    /// time: the stream is read as it is written, every whole sentence
    /// goes to the speech model right away, and the first words sound
    /// while the rest of the answer is still being made. Returns the
    /// whole reply, cleaned for speech, for the history.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails, the stream breaks, or a
    /// sentence fails to render.
    async fn speak_reply(
        &self,
        heard: &str,
        history: &[(String, String)],
        think: bool
    ) -> AppResult<String> {
        let client = client_with_timeout(CHAT_TIMEOUT)?;
        let url = format!("http://127.0.0.1:{}/v1/chat/completions", self.port);
        let body = self.chat_body(heard, history, think, true);
        let mut response = post(&client, &url, &self.api_key, &body)
            .await?
            .error_for_status()?;
        let mut fold = ReplyFold::default();
        let mut lines = String::new();
        let mut spoken = String::new();
        let mut barged = false;
        'stream: while let Some(chunk) = response.chunk().await? {
            lines.push_str(&String::from_utf8_lossy(&chunk));
            if lines.len() > STREAM_LINE_CAP {
                lines.clear();
                warn("The stream carried no line ends; the unread tail is dropped.");
            }
            while let Some(end) = lines.find('\n') {
                let line: String = lines.drain(..=end).collect();
                if let Some(delta) = chat_delta(line.trim()) {
                    fold.push(&delta);
                    for sentence in fold.take_sentences() {
                        spoken.push_str(&sentence);
                        spoken.push(' ');
                        self.speak(&self.voice, &sentence).await?;
                        if self.links.as_ref().is_some_and(|links| {
                            links.barge.load(std::sync::atomic::Ordering::Relaxed)
                        }) {
                            barged = true;
                            break 'stream;
                        }
                    }
                }
            }
        }
        let tail = fold.finish();
        if !tail.trim().is_empty() && !barged {
            spoken.push_str(&tail);
            self.speak(&self.voice, &tail).await?;
        }
        Ok(spoken.trim().to_string())
    }

    /// Render the text and stream the audio into the player as it is made.
    ///
    /// The request asks for streaming PCM — the audio arrives frame by
    /// frame, and the device starts on the first frames instead of after
    /// the whole render.
    async fn speak(&self, voice: &str, text: &str) -> AppResult<Option<audio::Recording>> {
        let spoken = speech_text(text);
        if spoken.is_empty() {
            return Ok(None);
        }
        remember(&self.own_voice, text);
        let client = client_with_timeout(SPEECH_TIMEOUT)?;
        let url = format!("http://127.0.0.1:{}/v1/audio/speech", self.port);
        let body = serde_json::json!({
            "model": self.tts,
            "input": spoken,
            "voice": voice,
            "response_format": "pcm",
            "stream": true
        });
        let mut response = post(&client, &url, &self.api_key, &body)
            .await?
            .error_for_status()?;
        let (sender, receiver) = sync_channel::<AppResult<Vec<u8>>>(32);
        let player = spawn_blocking(move || {
            audio::play_stream(receiver.into_iter().map(|answer| {
                answer.map_err(|error| xenon_voice::AppError::Forwarded {
                    message: error.to_string()
                })
            }))
        });
        info("Speaking...");
        if let Some(links) = &self.links {
            use std::sync::atomic::Ordering;
            links.mode.store(duplex::SPEAKING, Ordering::Relaxed);
            links.barge.store(false, Ordering::Relaxed);
            while let Some(chunk) = response.chunk().await? {
                if let Ok(mut queue) = links.render.lock() {
                    queue.extend(pcm_of(&chunk));
                }
                if sender.send(Ok(chunk.to_vec())).is_err() {
                    break;
                }
                if links.barge.load(Ordering::Relaxed) {
                    break;
                }
            }
            drop(sender);
            joined(player, "playback task").await??;
            links.mode.store(duplex::PROCESSING, Ordering::Relaxed);
            return Ok(None);
        }
        if self.barge {
            use std::sync::{
                Arc, Mutex,
                atomic::{AtomicBool, Ordering}
            };
            let ended = Arc::new(AtomicBool::new(false));
            let barge = Arc::new(AtomicBool::new(false));
            let render: Arc<Mutex<Vec<i16>>> = Arc::new(Mutex::new(Vec::new()));
            let mic = self.mic.clone();
            let delay = i32::try_from(self.barge_delay_ms).unwrap_or(180);
            let monitor = spawn_blocking({
                let render = Arc::clone(&render);
                let ended = Arc::clone(&ended);
                let barge = Arc::clone(&barge);
                move || {
                    audio::listen_during_playback(
                        &mic,
                        render.as_ref(),
                        ended.as_ref(),
                        barge.as_ref(),
                        delay
                    )
                }
            });
            while let Some(chunk) = response.chunk().await? {
                if let Ok(mut queue) = render.lock() {
                    queue.extend(pcm_of(&chunk));
                }
                if sender.send(Ok(chunk.to_vec())).is_err() {
                    break;
                }
                if barge.load(Ordering::Relaxed) {
                    break;
                }
            }
            drop(sender);
            ended.store(true, Ordering::Relaxed);
            let heard = joined(monitor, "barge monitor").await??;
            joined(player, "playback task").await??;
            return Ok(heard);
        }
        while let Some(chunk) = response.chunk().await? {
            if sender.send(Ok(chunk.to_vec())).is_err() {
                break;
            }
        }
        drop(sender);
        joined(player, "playback task").await??;
        Ok(None)
    }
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
    ASR_MODELS.contains(&id) || TTS_MODELS.contains(&id)
}

/// The error for a speech kind no listed model serves.
fn missing_model(name: &str) -> AppError {
    AppError::Generic {
        message: format!(
            "{name} is not served. Add it: xenon config set HALOGEN_NPU_MODELS ...,{name} — then restart the model"
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fs::remove_file;

    use super::*;

    #[test]
    fn the_first_listed_model_wins() {
        let listed = vec![
            "flash".to_string(),
            "qwen3-tts-1.7b-customvoice".to_string(),
        ];
        assert_eq!(
            pick_model(&listed, TTS_MODELS),
            Some("qwen3-tts-1.7b-customvoice".to_string())
        );
        assert_eq!(pick_model(&listed, ASR_MODELS), None);
    }

    #[test]
    fn a_speech_id_is_not_the_chat_model() {
        assert!(speech_model("qwen3-asr-0.6b"));
        assert!(!speech_model("halogen-qwen4-35b"));
    }

    /// Answer a request with what its route means to the pipeline.
    fn pipeline_responder(route: &str, _body: &[u8]) -> Vec<u8> {
        if route.contains("/v1/audio/transcriptions") {
            b"{\"text\":\"heard over the wire\"}".to_vec()
        } else if route.contains("/v1/chat/completions") {
            b"{\"choices\":[{\"message\":{\"content\":\"mock reply\"}}]}".to_vec()
        } else {
            b"{\"data\":[{\"id\":\"mock-flash\"},{\"id\":\"qwen3-asr-0.6b\"},{\"id\":\"qwen3-tts-0.6b-customvoice\"}]}".to_vec()
        }
    }

    /// A server that answers the routes the pipeline calls, on a free port.
    fn mock_server() -> crate::testing::mock_server::MockServer {
        crate::testing::mock_server::MockServer::start(pipeline_responder)
    }

    /// A mock server and the session prepared against it.
    async fn prepared_session() -> (crate::testing::mock_server::MockServer, Session) {
        let server = mock_server();
        let config = Config {
            port: Some(server.port),
            ..Config::default()
        };
        let session = Session::prepare(&config)
            .await
            .expect("the session resolves");
        (server, session)
    }

    #[tokio::test]
    async fn the_pipeline_prepares_transcribes_and_replies() {
        let (_server, session) = prepared_session().await;
        assert_eq!(session.chat_id, "mock-flash");
        assert_eq!(session.asr, "qwen3-asr-0.6b");
        assert_eq!(session.tts, "qwen3-tts-0.6b-customvoice");
        let recording = session.scratch.path().join("test.wav");
        audio::write_wav(
            &recording,
            &audio::Recording {
                samples:     vec![0_i16; 1_600],
                sample_rate: 16_000
            }
        )
        .expect("the wav is written");
        let transcript = session.transcribe(&recording).await.expect("transcribed");
        assert_eq!(transcript, "heard over the wire");
        let body = session.chat_body("hello", &[], false, true);
        assert_eq!(body["model"], "mock-flash");
        assert_eq!(body["stream"], serde_json::json!(true));
        assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
        let _ = remove_file(&recording);
    }

    #[tokio::test]
    async fn the_scratch_folder_goes_with_the_session() {
        let (_server, session) = prepared_session().await;
        let scratch = session.scratch.path().to_path_buf();
        assert!(scratch.is_dir(), "the session makes its folder");
        drop(session);
        assert!(!scratch.exists(), "the folder goes with the session");
    }

    #[test]
    fn a_voice_switch_tolerates_an_unknown_key_in_the_file() {
        let dir = tempfile::tempdir().expect("the dir");
        let file = dir.path().join("config.env");
        std::fs::write(&file, "VOICE=serena\nUNKNOWN_KEY=42\n").expect("the seed file");
        super::persist_voice(&file, "aiden").expect("the switch saves");
        let after = std::fs::read_to_string(&file).expect("the read back");
        assert!(after.contains("VOICE=aiden"), "{after}");
        assert!(after.contains("UNKNOWN_KEY=42"), "{after}");
    }

    #[tokio::test]
    async fn a_silent_server_answers_with_a_clear_error() {
        let config = Config {
            port: Some(9),
            ..Config::default()
        };
        let outcome = Session::prepare(&config).await;
        let error = outcome.err().expect("nothing answers on port 9");
        assert!(error.to_string().contains("xenon start"));
    }
}
