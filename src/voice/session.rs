// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! One session: the server, the models, the speaking voice, and the work
//! directory the audio lands in.

use std::{
    collections::VecDeque,
    fs::{create_dir_all, remove_file, rename},
    sync::{Mutex, mpsc::sync_channel},
    time::Duration
};

use tokio::task::spawn_blocking;
use xenon_voice::{audio, duplex};

use super::{
    KEPT_SEQ, agent, build_multipart, joined, listed_models, missing_model, pcm_of, persist_voice,
    pick_model, post, speech_model,
    text::{ReplyFold, chat_delta, filler, remember, speech_text}
};
use crate::{
    cli::output::{info, warn},
    config::{Config, source_path},
    error::{AppError, AppResult},
    http::{client_with_timeout, multipart_post},
    server::{server_answers, trim_kept_recordings, voice_kept_dir}
};

/// The speech-to-text model the server serves, in the order preferred.
pub(super) const ASR_MODELS: &[&str] = &["qwen3-asr-0.6b", "qwen3-asr-1.7b"];

/// The text-to-speech model the server serves, in the order preferred.
pub(super) const TTS_MODELS: &[&str] =
    &["qwen3-tts-0.6b-customvoice", "qwen3-tts-1.7b-customvoice"];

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

/// How long a speech render may take.
const SPEECH_TIMEOUT: Duration = Duration::from_secs(120);

/// The most a single stream line may hold before it is dropped: an SSE
/// line ends on a newline, so a line past this is a broken stream.
const STREAM_LINE_CAP: usize = 64 * 1024;

/// The turns of the conversation the model sees, oldest dropped first.
pub(super) const HISTORY_TURNS: usize = 10;

/// Everything one session needs: the server, the models, the speaking
/// voice, and the work directory the audio lands in.
pub(super) struct Session {
    pub(super) port: u16,
    pub(super) api_key: String,
    asr: String,
    tts: String,
    pub(super) chat_id: String,
    pub(super) voice: String,
    pub(super) end_silence_ms: u64,
    pub(super) min_record_ms: u64,
    turns: usize,
    barge: bool,
    barge_delay_ms: u64,
    pub(super) mic: xenon_voice::InputDevice,
    pub(super) speaker: String,
    source: std::path::PathBuf,
    pub(super) links: Option<duplex::Links>,
    asr_language: String,

    /// The scratch folder the audio lands in. It goes with the session, so
    /// a run leaves nothing behind in the system's temporary folder; a
    /// recording kept for diagnosis already lives in the state folder.
    scratch: tempfile::TempDir,

    pub(super) own_voice: Mutex<VecDeque<String>>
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
    pub(super) async fn prepare(config: &Config) -> AppResult<Self> {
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
    pub(super) async fn respond(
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
    pub(super) async fn listen(&self) -> AppResult<String> {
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
    pub(super) async fn transcribe_samples(
        &self,
        captured: &audio::Recording
    ) -> AppResult<String> {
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
    pub(super) async fn speak(
        &self,
        voice: &str,
        text: &str
    ) -> AppResult<Option<audio::Recording>> {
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

#[cfg(test)]
mod tests {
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
}
