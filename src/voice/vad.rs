// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Where a spoken turn ends.
//!
//! The Silero voice activity detector decides, chunk by chunk, whether
//! someone is speaking, and the [`Endpointer`] folds its verdicts into a
//! turn: a turn ends after [`END_SILENCE_MS`] of silence that follows
//! speech, or at [`MAX_RECORD_MS`] however it went.

use num_traits::ToPrimitive;
use silero_vad_rust::silero_vad::model::{OnnxModel, load_silero_vad};

use crate::error::{AppError, AppResult};

/// The silence that ends a spoken turn.
pub const END_SILENCE_MS: u64 = 900;

/// The least a recording runs, so the speaker has the time to say a phrase
/// after the tone.
pub const MIN_RECORD_MS: u64 = 2_500;

/// The longest a recording may run however it went.
///
/// A spoken turn rarely outlives half a minute; a longer cap only
/// collects the room, and the room is not addressed to anyone.
pub const MAX_RECORD_MS: u64 = 45_000;

/// The sample rate the detector wants; the recording is folded down to it.
pub const VAD_RATE: u32 = 16_000;

/// The mean absolute sample a frame must carry to count as voice.
///
/// The room noise of a quiet desk sits far below this; a speaking voice
/// sits far above it.
pub const VOICE_FLOOR: u64 = 300;

/// The probability of speech at which a detector chunk counts as voice.
pub const VOICE_PROBABILITY: f32 = 0.5;

/// How far above the measured room noise a frame must sit to count as
/// voice, so a television across the room is heard as the room, not as
/// the speaker.
pub const NOISE_MARGIN: f64 = 3.0;

/// The length of one detector chunk, in samples at [`VAD_RATE`]; the
/// Silero model reads exactly this window.
const DETECTOR_CHUNK: usize = 512;

/// The length of one detector frame, in milliseconds.
pub const FRAME_MS: u64 = 30;

/// How the turn has gone so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnState {
    /// Nobody has spoken yet.
    Waiting,
    /// Someone is speaking, or the trailing silence has not run out yet.
    Speaking,
    /// The silence after speech ran out: the turn is over.
    Ended
}

/// The endpointing state machine over one recording.
///
/// The verdicts come from [`SpeechGate`]; the machine folds them into the
/// turn state and owns every timing.
pub struct Endpointer {
    state:          TurnState,
    silence_ms:     u64,
    total_ms:       u64,
    min_record_ms:  u64,
    end_silence_ms: u64,
    speech_frames:  u32
}

impl Default for Endpointer {
    fn default() -> Self {
        Self::new()
    }
}

impl Endpointer {
    /// The state machine with the minimum recording length the speaker
    /// needs.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_min_record(MIN_RECORD_MS)
    }

    /// The state machine that ends the turn no earlier than `min_record_ms`
    /// into the recording.
    #[must_use]
    pub const fn with_min_record(min_record_ms: u64) -> Self {
        Self::with_timing(min_record_ms, END_SILENCE_MS)
    }

    /// The state machine with both timings set: how long a recording at
    /// least runs, and how much silence after speech ends the turn.
    #[must_use]
    pub const fn with_timing(min_record_ms: u64, end_silence_ms: u64) -> Self {
        Self {
            state: TurnState::Waiting,
            silence_ms: 0,
            total_ms: 0,
            min_record_ms,
            end_silence_ms,
            speech_frames: 0
        }
    }

    /// Feed one frame whose verdict is already known, and get the state of
    /// the turn.
    ///
    /// The machine needs a couple of voice frames before it calls the turn
    /// spoken, so a click does not.
    pub const fn feed_frame(&mut self, voiced: bool) -> TurnState {
        const VOICE_FRAMES_TO_START: u32 = 2;
        self.total_ms += FRAME_MS;
        match self.state {
            TurnState::Waiting => {
                if voiced {
                    self.speech_frames += 1;
                    if self.speech_frames >= VOICE_FRAMES_TO_START {
                        self.state = TurnState::Speaking;
                    }
                } else {
                    self.speech_frames = 0;
                }
            }
            TurnState::Speaking => {
                if voiced {
                    self.silence_ms = 0;
                } else {
                    self.silence_ms += FRAME_MS;
                    if self.silence_ms >= self.end_silence_ms
                        && self.total_ms >= self.min_record_ms
                    {
                        self.state = TurnState::Ended;
                    }
                }
            }
            TurnState::Ended => {}
        }
        if self.total_ms >= MAX_RECORD_MS {
            self.state = TurnState::Ended;
        }
        self.state
    }
}

/// The voice verdict over one recording, by the Silero model.
///
/// The model reads a fixed window ([`DETECTOR_CHUNK`] samples) and carries
/// its state from one window to the next, so the verdict hears the phrase,
/// not the frame. A frame counts as voice when the model says so **and**
/// the frame carries real energy above [`VOICE_FLOOR`]: a fan or a hard
/// drive can fool one check, but not both at once.
pub struct SpeechGate {
    vad:    OnnxModel,
    buffer: Vec<f32>,
    voiced: bool,
    warned: bool,
    floor:  NoiseFloor
}

impl SpeechGate {
    /// The gate with the bundled model loaded and its stream state empty.
    ///
    /// # Errors
    ///
    /// Returns an error when the model cannot be loaded — the ONNX
    /// runtime is missing or broken.
    pub fn new() -> AppResult<Self> {
        let vad = load_silero_vad().map_err(|error| AppError::Generic {
            message: format!("The voice detector failed to load: {error}")
        })?;
        Ok(Self {
            vad,
            buffer: Vec::new(),
            voiced: false,
            warned: false,
            floor: NoiseFloor::default()
        })
    }

    /// The verdict over one mono 16-bit frame at [`VAD_RATE`].
    #[must_use]
    pub fn gate(&mut self, frame: &[i16]) -> bool {
        let count = u64::try_from(frame.len()).unwrap_or(1).max(1);
        let mean_abs = frame
            .iter()
            .map(|sample| u64::try_from(sample.abs()).unwrap_or(0))
            .sum::<u64>()
            / count;
        self.buffer
            .extend(frame.iter().map(|sample| f32::from(*sample) / 32_768.0));
        while self.buffer.len() >= DETECTOR_CHUNK {
            let chunk: Vec<f32> = self.buffer.drain(..DETECTOR_CHUNK).collect();
            match self.vad.forward_chunk(&chunk, VAD_RATE) {
                Ok(probs) => {
                    self.voiced = probs.get([0, 0]).copied().unwrap_or(0.0) >= VOICE_PROBABILITY;
                }
                Err(error) => {
                    if !self.warned {
                        self.warned = true;
                        crate::cli::output::warn(&format!(
                            "The voice detector failed once: {error}"
                        ));
                    }
                }
            }
        }
        self.floor.observe(mean_abs, self.voiced);
        self.floor.passes(mean_abs) && self.voiced
    }
}

/// The room noise the gate has heard, and whether a frame rises above it.
///
/// The floor follows the frames the detector calls non-voice, so a quiet
/// room keeps the [`VOICE_FLOOR`] bar and a noisy one raises the bar to
/// [`NOISE_MARGIN`] times the noise, where a speaking voice at speaking
/// distance still clears it.
#[derive(Debug, Default)]
pub struct NoiseFloor {
    mean: f64
}

impl NoiseFloor {
    /// Fold one frame's energy into the estimate.
    ///
    /// A frame the detector calls voice is data about the voice, not the
    /// room, and is skipped; the rest pull the estimate toward them.
    pub fn observe(&mut self, mean_abs: u64, voiced: bool) {
        if voiced {
            return;
        }
        let Some(mean_abs) = mean_abs.to_f64() else {
            return;
        };
        self.mean = self.mean.mul_add(0.9, mean_abs * 0.1);
    }

    /// Whether a frame carries real voice energy over the room.
    #[must_use]
    pub fn passes(&self, mean_abs: u64) -> bool {
        let Some(mean_abs) = mean_abs.to_f64() else {
            return false;
        };
        let bar = (self.mean * NOISE_MARGIN).max(VOICE_FLOOR.to_f64().unwrap_or(f64::MAX));
        mean_abs >= bar
    }
}

/// Fold `samples` at `from` down to [`VAD_RATE`], mono to mono.
///
/// A device that answers at any other rate is resampled by `rubato`, so
/// the speech spectrum survives the fold.
///
/// # Errors
///
/// Returns an error when the resampler cannot be built or the buffers
/// cannot be processed.
pub fn to_vad_rate(samples: &[i16], from: u32) -> AppResult<Vec<i16>> {
    crate::voice::audio::resample(samples, from, VAD_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_alone_never_starts_or_ends_a_turn() {
        let mut endpointer = Endpointer::new();
        for _ in 0..200 {
            assert_eq!(endpointer.feed_frame(false), TurnState::Waiting);
        }
    }

    #[test]
    fn a_couple_of_voice_frames_start_the_turn() {
        let mut endpointer = Endpointer::new();
        assert_eq!(endpointer.feed_frame(true), TurnState::Waiting);
        assert_eq!(endpointer.feed_frame(true), TurnState::Speaking);
    }

    #[test]
    fn silence_after_speech_ends_the_turn() {
        let mut endpointer = Endpointer::with_min_record(0);
        endpointer.feed_frame(true);
        endpointer.feed_frame(true);
        assert_eq!(endpointer.feed_frame(true), TurnState::Speaking);
        let silence_frames = (END_SILENCE_MS / FRAME_MS) as usize;
        for _ in 0..silence_frames - 1 {
            assert_eq!(endpointer.feed_frame(false), TurnState::Speaking);
        }
        assert_eq!(endpointer.feed_frame(false), TurnState::Ended);
    }

    #[test]
    fn the_turn_outlives_the_minimum() {
        let mut endpointer = Endpointer::new();
        endpointer.feed_frame(true);
        endpointer.feed_frame(true);
        let silence_frames = (END_SILENCE_MS / FRAME_MS) as usize;
        for _ in 0..silence_frames * 2 {
            let state = endpointer.feed_frame(false);
            assert_ne!(state, TurnState::Ended, "ended before {MIN_RECORD_MS} ms");
        }
    }

    #[test]
    fn the_turn_never_outlives_the_cap() {
        let mut endpointer = Endpointer::with_min_record(0);
        let cap_frames = (MAX_RECORD_MS / FRAME_MS) as usize;
        for _ in 0..cap_frames - 1 {
            assert_ne!(endpointer.feed_frame(true), TurnState::Ended);
        }
        assert_eq!(endpointer.feed_frame(true), TurnState::Ended);
    }

    #[test]
    fn the_room_noise_raises_the_bar() {
        let mut floor = NoiseFloor::default();
        assert!(floor.passes(VOICE_FLOOR));
        for _ in 0..200 {
            floor.observe(200, false);
        }
        assert!(!floor.passes(300), "the room murmur must not pass");
        assert!(floor.passes(2_000), "a speaking voice must pass");
    }

    #[test]
    fn voice_frames_do_not_pull_the_floor() {
        let mut floor = NoiseFloor::default();
        for _ in 0..100 {
            floor.observe(5_000, true);
        }
        assert!(floor.passes(VOICE_FLOOR), "the bar stays at the silence");
    }

    #[test]
    fn the_rate_folds_down_to_the_detector() {
        let loud: Vec<i16> = vec![1_000; 4_800];
        let folded = to_vad_rate(&loud, 48_000).expect("resampled");
        assert!((1_580..=1_620).contains(&folded.len()));
        let middle = &folded[200..folded.len() - 200];
        assert!(middle.iter().all(|sample| *sample == 1_000));
        let same = to_vad_rate(&loud, VAD_RATE).expect("kept");
        assert_eq!(same.len(), loud.len());
    }
}
