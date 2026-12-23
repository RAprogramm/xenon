// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The audio devices of the host, captured and played in the process.
//!
//! The capture runs on the default input at its own rate, downmixed to
//! mono, with the buffer the device chooses — the fixed-size buffers stall
//! `PulseAudio` record streams. The playback takes the streaming PCM of the
//! speech model, folds it to the output device's rate, and plays it.

use std::{
    sync::{Arc, Mutex, atomic::Ordering},
    thread::sleep,
    time::Duration
};

use cpal::{
    BufferSize,
    traits::{DeviceTrait, StreamTrait}
};

use crate::{
    AppError, AppResult,
    vad::{FRAME_MS, VAD_RATE},
    warn
};

mod devices;
mod echo;
mod frames;
mod render;

pub(crate) use devices::{device_error, open_microphone, output_device};
pub use devices::{
    device_name, input_device_for, list_devices, output_name_for, read_wav, write_wav
};
pub(crate) use echo::{
    BARGE_END_SILENCE_MS, BARGE_FLOOR, BARGE_MAX_MS, BARGE_ONSET_MS, capture_interrupt,
    echo_processing, listen_frame
};
pub use frames::QUEUE_MS;
pub(crate) use frames::{frame_level, frame_sample_count, lock, take_samples};
pub use render::{downmix, expand, resample};

/// The rate the speech model's streaming PCM answers at.
pub const SPEECH_RATE: u32 = 24_000;

/// What one capture turn produced.
#[derive(Debug)]
pub struct Recording {
    /// The mono samples at the device's own rate.
    pub samples:     Vec<i16>,
    /// The rate the samples sit at.
    pub sample_rate: u32
}

/// Record one turn; `None` when nobody starts speaking within `wait`.
///
/// The window covers only the wait for the first word: once someone
/// speaks, the turn runs to its natural silence — the patience after the
/// last word is `end_silence_ms`, so a thinking pause mid-sentence does
/// not cut the phrase.
///
/// # Arguments
///
/// * `wait` — the deadline for the speech to begin; `None` waits forever.
/// * `end_silence_ms` — the silence after speech that ends the turn.
///
/// # Errors
///
/// Returns an error when the host has no input device or the device
/// refuses the stream.
pub fn record_turn(
    device: &super::InputDevice,
    wait: Option<Duration>,
    end_silence_ms: u64,
    min_record_ms: u64
) -> AppResult<Option<Recording>> {
    use crate::vad::{Endpointer, FRAME_MS, SpeechGate, TurnState, to_vad_rate};
    let (rate, stream, shared) = open_microphone(device.cpal())?;
    let mut endpointer = Endpointer::with_timing(min_record_ms, end_silence_ms);
    let mut gate = SpeechGate::new()?;
    let frame_samples = frame_sample_count(rate);
    let began = std::time::Instant::now();
    let mut pcm: Vec<i16> = Vec::new();
    let mut frame: Vec<i16> = Vec::with_capacity(frame_samples);
    loop {
        sleep(std::time::Duration::from_millis(FRAME_MS));
        let taken = take_samples(&shared, frame_samples - frame.len());
        pcm.extend_from_slice(&taken);
        frame.extend_from_slice(&taken);
        if frame.len() < frame_samples {
            continue;
        }
        let voiced_frame = to_vad_rate(&frame, rate)?;
        frame.clear();
        let state = endpointer.feed_frame(gate.gate(&voiced_frame));
        if matches!(state, TurnState::Ended) {
            break;
        }
        if state == TurnState::Waiting
            && let Some(deadline) = wait
            && began.elapsed() > deadline
        {
            drop(stream);
            return Ok(None);
        }
    }
    drop(stream);
    Ok(Some(Recording {
        samples:     pcm,
        sample_rate: rate
    }))
}

/// Watch the microphone while the assistant speaks, and capture a person
/// talking over it.
///
/// The monitor runs the WebRTC audio processing: the samples the speaker
/// plays ride in as the render signal, the echo canceller subtracts them
/// from the microphone, and the onset detection runs on the cleaned
/// signal — so the assistant's own voice on the speakers does not cut it
/// off. The capture it returns is the cleaned, noise-suppressed speech,
/// ready for the transcription.
///
/// # Arguments
///
/// * `device` — the microphone to watch.
/// * `render` — the samples the assistant speaks, at the speech rate.
/// * `ended` — set by the caller once the playback finished on its own; the
///   monitor then gives up without a capture.
/// * `barge` — the flag the monitor sets the moment it fires.
/// * `delay_ms` — the rough age of the echo: the output buffering plus the
///   speaker's own path.
///
/// # Errors
///
/// Returns an error when the host has no input device or the device
/// refuses the stream.
pub fn listen_during_playback(
    device: &super::InputDevice,
    render: &std::sync::Mutex<Vec<i16>>,
    ended: &std::sync::atomic::AtomicBool,
    barge: &std::sync::atomic::AtomicBool,
    delay_ms: i32
) -> AppResult<Option<Recording>> {
    let mut processing = echo_processing();
    let (rate, stream, shared) = open_microphone(device.cpal())?;
    let frame_samples = frame_sample_count(rate);
    let mut frame: Vec<i16> = Vec::with_capacity(frame_samples);
    let mut hot_ms = 0u64;
    processing
        .set_stream_delay_ms(delay_ms)
        .map_err(|error| AppError::Generic {
            message: format!("The echo delay refused: {error}")
        })?;
    loop {
        sleep(std::time::Duration::from_millis(FRAME_MS));
        if ended.load(Ordering::Relaxed) && !barge.load(Ordering::Relaxed) {
            drop(stream);
            return Ok(None);
        }
        let taken = take_samples(&shared, frame_samples - frame.len());
        frame.extend_from_slice(&taken);
        if frame.len() < frame_samples {
            continue;
        }
        let cleaned = listen_frame(&mut processing, render, &frame, rate)?;
        let level = frame_level(&cleaned);
        if level >= BARGE_FLOOR {
            hot_ms += FRAME_MS;
        } else {
            hot_ms = 0;
        }
        if hot_ms < BARGE_ONSET_MS {
            continue;
        }
        barge.store(true, Ordering::Relaxed);
        let mut pcm: Vec<i16> = Vec::new();
        capture_interrupt(&mut processing, &shared, rate, &mut pcm)?;
        drop(stream);
        return Ok(Some(Recording {
            samples:     pcm,
            sample_rate: VAD_RATE
        }));
    }
}

/// Play the speech model's streaming PCM through the default output.
///
/// The chunks arrive as they are made; the resampler folds the model's
/// 24 kHz mono to whatever the device wants, and the stream ends when the
/// render is done.
///
/// # Errors
///
/// Returns an error when the host has no output device, the device refuses
/// the stream, or the render fails.
pub fn play_stream(chunks: impl Iterator<Item = AppResult<Vec<u8>>>) -> AppResult<()> {
    let device = output_device()?;
    let config = device
        .default_output_config()
        .map_err(|error| device_error("speaker", &error))?;
    let rate = config.sample_rate();
    let channels = usize::from(config.channels());
    let stream_config = cpal::StreamConfig {
        channels:    config.channels(),
        sample_rate: rate,
        buffer_size: BufferSize::Default
    };
    let queue: Arc<Mutex<Vec<i16>>> = Arc::new(Mutex::new(Vec::new()));
    let stream_queue = Arc::clone(&queue);
    let stream = device
        .build_output_stream(
            stream_config,
            move |data: &mut [i16], _: &cpal::OutputCallbackInfo| {
                if let Ok(mut samples) = stream_queue.lock() {
                    let take = data.len().min(samples.len());
                    data[..take].copy_from_slice(&samples[..take]);
                    data[take..].fill(0);
                    samples.drain(..take);
                }
            },
            move |error| {
                warn(&format!("The speaker skipped a stretch: {error}"));
            },
            None
        )
        .map_err(|error| device_error("speaker", &error))?;
    stream
        .play()
        .map_err(|error| device_error("speaker", &error))?;
    let mut held_ms = 0u64;
    for chunk in chunks {
        let pcm = chunk?;
        let samples: Vec<i16> = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();
        let expanded = expand(&resample(&samples, SPEECH_RATE, rate)?, channels);
        while held_ms >= QUEUE_MS {
            sleep(std::time::Duration::from_millis(FRAME_MS));
            let queued = lock(&queue)?.len();
            held_ms = u64::try_from(queued).unwrap_or(0) * 1_000
                / u64::from(rate * u32::try_from(channels).unwrap_or(1));
        }
        held_ms += u64::try_from(expanded.len()).unwrap_or(0) * 1_000
            / u64::from(rate * u32::try_from(channels).unwrap_or(1));
        lock(&queue)?.extend(expanded);
    }
    let render_ms = u64::try_from(lock(&queue)?.len()).unwrap_or(0) * 1000
        / u64::from(rate * u32::try_from(channels).unwrap_or(1));
    for _ in 0..(render_ms / 50 + 120) {
        sleep(std::time::Duration::from_millis(50));
        if lock(&queue)?.is_empty() {
            break;
        }
    }
    Ok(())
}
