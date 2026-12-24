// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The speech render: text goes to the speech model, and the audio
//! streams into the player as it is made.

use std::{
    sync::{atomic::Ordering, mpsc::sync_channel},
    time::Duration
};

use tokio::task::spawn_blocking;
use xenon_voice::{audio, duplex};

use super::super::Session;
use crate::{
    cli::output::info,
    error::AppResult,
    http::client_with_timeout,
    voice::{
        joined, pcm_of, post,
        text::{remember, speech_text}
    }
};

/// How long a speech render may take.
const SPEECH_TIMEOUT: Duration = Duration::from_secs(120);

impl Session {
    /// Render the text and stream the audio into the player as it is made.
    ///
    /// The request asks for streaming PCM — the audio arrives frame by
    /// frame, and the device starts on the first frames instead of after
    /// the whole render.
    pub async fn speak(&self, voice: &str, text: &str) -> AppResult<Option<audio::Recording>> {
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
