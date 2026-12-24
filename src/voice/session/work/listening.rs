// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The microphone side of a session: the recording of one spoken turn,
//! the transcription of it to text, and the recording that carried no
//! speech, kept for diagnosis.

use std::{
    fs::{create_dir_all, remove_file, rename},
    time::Duration
};

use tokio::task::spawn_blocking;
use xenon_voice::audio;

use super::super::Session;
use crate::{
    cli::output::{info, warn},
    error::{AppError, AppResult},
    http::{client_with_timeout, multipart_post},
    server::{trim_kept_recordings, voice_kept_dir},
    voice::{KEPT_SEQ, build_multipart, joined}
};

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

impl Session {
    /// Record until the voice falls silent, transcribe, return the text.
    ///
    /// A desktop notification with the system sound marks the moment to
    /// speak — the channel the machine already has, no tone generation.
    pub async fn listen(&self) -> AppResult<String> {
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
    pub async fn transcribe_samples(&self, captured: &audio::Recording) -> AppResult<String> {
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
    pub async fn transcribe(&self, recording: &std::path::Path) -> AppResult<String> {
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
    pub async fn upload(&self, recording: &std::path::Path) -> AppResult<String> {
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
}
