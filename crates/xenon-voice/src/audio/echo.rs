// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The WebRTC audio processing: the echo canceller, the noise
//! suppression, the gain control, and the high pass.

use std::{sync::Mutex, thread::sleep};

use super::{
    frames::{frame_level, lock},
    render::resample
};
use crate::{AppError, AppResult};

/// The mean absolute sample the barge-in monitor needs; the speaker's own
/// voice sits below it, a person talking over it above.
pub const BARGE_FLOOR: u64 = 2 * 300;

/// The milliseconds of sustained voice the barge-in monitor needs, so a
/// click or a syllable of echo does not cut the assistant off.
pub const BARGE_ONSET_MS: u64 = 300;

pub const BARGE_END_SILENCE_MS: u64 = 900;
pub const BARGE_MAX_MS: u64 = 15_000;

/// After the interruption fired, capture the person to their own silence.
///
/// The frames run through the same audio processing, so the echo of the
/// reply that is still ringing does not reach the transcription.
pub fn capture_interrupt(
    processing: &mut sonora::AudioProcessing,
    shared: &Mutex<Vec<i16>>,
    rate: u32,
    pcm: &mut Vec<i16>
) -> AppResult<()> {
    let mut silence_ms = 0u64;
    let mut total_ms = 0u64;
    loop {
        sleep(std::time::Duration::from_millis(crate::vad::FRAME_MS));
        let taken: Vec<i16> = {
            let mut samples = lock(shared)?;
            let take = samples.len();
            samples.drain(..take).collect()
        };
        let captured = resample(&taken, rate, crate::vad::VAD_RATE)?;
        let cleaned = clean_capture(processing, &captured)?;
        let level = frame_level(&cleaned);
        pcm.extend_from_slice(&cleaned);
        total_ms += crate::vad::FRAME_MS;
        if level >= crate::vad::VOICE_FLOOR {
            silence_ms = 0;
        } else {
            silence_ms += crate::vad::FRAME_MS;
        }
        if silence_ms >= BARGE_END_SILENCE_MS || total_ms >= BARGE_MAX_MS {
            return Ok(());
        }
    }
}

/// One frame of the barge monitor: feed the echo canceller the render
/// side and clean the capture, return the cleaned frame.
/// The audio processing the echo canceller runs on: canceller, noise
/// suppression, gain control and the high pass, at their defaults.
#[must_use]
pub fn echo_processing() -> sonora::AudioProcessing {
    sonora::AudioProcessing::builder()
        .config(sonora::Config {
            echo_canceller: Some(sonora::config::EchoCanceller::default()),
            noise_suppression: Some(sonora::config::NoiseSuppression::default()),
            gain_controller2: Some(sonora::config::GainController2::default()),
            high_pass_filter: Some(sonora::config::HighPassFilter::default()),
            ..sonora::Config::default()
        })
        .build()
}

pub fn listen_frame(
    processing: &mut sonora::AudioProcessing,
    render: &Mutex<Vec<i16>>,
    frame: &[i16],
    rate: u32
) -> AppResult<Vec<i16>> {
    use crate::vad::VAD_RATE;
    let captured = resample(frame, rate, VAD_RATE)?;
    let mut far = {
        let queue = lock(render)?;
        let wanted =
            usize::try_from(u64::from(VAD_RATE) * crate::vad::FRAME_MS / 1000).unwrap_or(480);
        recent_render(&queue, wanted)
    };
    {
        let mut queue = lock(render)?;
        let keep = queue.len().saturating_sub(2_000);
        queue.drain(..keep);
    }
    far.resize(
        (u64::from(VAD_RATE) * crate::vad::FRAME_MS / 1000) as usize,
        0
    );
    let mut render_out = vec![0i16; far.len()];
    processing
        .process_render_i16(&far, &mut render_out)
        .map_err(|error| AppError::Generic {
            message: format!("The echo render failed: {error}")
        })?;
    clean_capture(processing, &captured)
}

/// The last `wanted` samples of the render side, oldest sample first.
///
/// The canceller needs the reference in order, not reversed: feeding it
/// backwards makes the alignment meaningless, so the echo it is told to
/// cancel is a phantom that never matches — and the residual it leaves
/// behind is the speaker's own voice, which the floor then drops.
fn recent_render(queue: &[i16], wanted: usize) -> Vec<i16> {
    if queue.len() <= wanted {
        return queue.to_vec();
    }
    let start = queue.len() - wanted;
    queue[start..].to_vec()
}

/// Clean one captured frame through the echo canceller.
///
/// # Errors
///
/// Returns an error when the canceller refuses the frame.
fn clean_capture(
    processing: &mut sonora::AudioProcessing,
    captured: &[i16]
) -> AppResult<Vec<i16>> {
    let mut cleaned = vec![0i16; captured.len().max(1)];
    processing
        .process_capture_i16(captured, &mut cleaned)
        .map_err(|error| AppError::Generic {
            message: format!("The echo clean failed: {error}")
        })?;
    Ok(cleaned)
}
