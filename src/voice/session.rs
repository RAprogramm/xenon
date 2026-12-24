// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! One session: the server, the models, the speaking voice, and the work
//! directory the audio lands in.

use std::{collections::VecDeque, sync::Mutex};

use xenon_voice::{audio, duplex};

use super::{listed_models, missing_model, pick_model, speech_model};
use crate::{
    config::{Config, source_path},
    error::{AppError, AppResult},
    server::server_answers
};

/// The speech-to-text model the server serves, in the order preferred.
pub(super) const ASR_MODELS: &[&str] = &["qwen3-asr-0.6b", "qwen3-asr-1.7b"];

/// The text-to-speech model the server serves, in the order preferred.
pub(super) const TTS_MODELS: &[&str] =
    &["qwen3-tts-0.6b-customvoice", "qwen3-tts-1.7b-customvoice"];

/// The turns of the conversation the model sees, oldest dropped first.
pub(super) const HISTORY_TURNS: usize = 10;

mod work;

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
