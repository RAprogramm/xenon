// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The audio devices of the host, captured and played in the process.
//!
//! The capture runs on the default input at its own rate, downmixed to
//! mono, with the buffer the device chooses — the fixed-size buffers stall
//! `PulseAudio` record streams. The playback takes the streaming PCM of the
//! speech model, folds it to the output device's rate, and plays it.

use std::{
    sync::{Arc, Mutex},
    time::Duration
};

use audioadapter::Adapter;
use audioadapter_buffers::owned::InterleavedOwned;
use cpal::{
    BufferSize,
    traits::{DeviceTrait, HostTrait, StreamTrait}
};
use num_traits::ToPrimitive;
use rubato::Resampler;

use crate::error::{AppError, AppResult};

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

/// The mean absolute sample the barge-in monitor needs; the speaker's own
/// voice sits below it, a person talking over it above.
pub(crate) const BARGE_FLOOR: u64 = 2 * 300;

/// The resampler's chunk hint; `process_all_into_buffer` buffers any
/// length around it.
const RESAMPLE_CHUNK: usize = 1_024;

/// The milliseconds of sustained voice the barge-in monitor needs, so a
/// click or a syllable of echo does not cut the assistant off.
pub(crate) const BARGE_ONSET_MS: u64 = 300;

/// The cap of one barge-in capture, however long the interrupter talks.
pub(crate) const BARGE_MAX_MS: u64 = 15_000;

/// The silence after the interrupter stopped that ends the capture.
pub(crate) const BARGE_END_SILENCE_MS: u64 = 900;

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
    device: &cpal::Device,
    wait: Option<Duration>,
    end_silence_ms: u64,
    min_record_ms: u64
) -> AppResult<Option<Recording>> {
    use crate::voice::vad::{Endpointer, FRAME_MS, SpeechGate, TurnState, to_vad_rate};
    let config = device
        .default_input_config()
        .map_err(|error| device_error("microphone", &error))?;
    let rate = config.sample_rate();
    let channels = usize::from(config.channels());
    let stream_config = cpal::StreamConfig {
        channels:    config.channels(),
        sample_rate: rate,
        buffer_size: BufferSize::Default
    };
    let shared: Arc<Mutex<Vec<i16>>> = Arc::new(Mutex::new(Vec::new()));
    let stream_samples = Arc::clone(&shared);
    let stream = device
        .build_input_stream(
            stream_config,
            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                if let Ok(mut samples) = stream_samples.lock() {
                    samples.extend(downmix(data, channels));
                }
            },
            move |error| {
                crate::cli::output::warn(&format!("The microphone skipped a stretch: {error}"));
            },
            None
        )
        .map_err(|error| device_error("microphone", &error))?;
    stream
        .play()
        .map_err(|error| device_error("microphone", &error))?;
    let mut endpointer = Endpointer::with_timing(min_record_ms, end_silence_ms);
    let mut gate = SpeechGate::new()?;
    let frame_samples = frame_sample_count(rate);
    let began = std::time::Instant::now();
    let mut pcm: Vec<i16> = Vec::new();
    let mut frame: Vec<i16> = Vec::with_capacity(frame_samples);
    loop {
        std::thread::sleep(std::time::Duration::from_millis(FRAME_MS));
        let taken: Vec<i16> = {
            let mut samples = lock(&shared)?;
            let take = (frame_samples - frame.len()).min(samples.len());
            samples.drain(..take).collect()
        };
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

/// After the interruption fired, capture the person to their own silence.
///
/// The frames run through the same audio processing, so the echo of the
/// reply that is still ringing does not reach the transcription.
fn capture_interrupt(
    processing: &mut sonora::AudioProcessing,
    shared: &Mutex<Vec<i16>>,
    rate: u32,
    pcm: &mut Vec<i16>
) -> AppResult<()> {
    let mut silence_ms = 0u64;
    let mut total_ms = 0u64;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(
            crate::voice::vad::FRAME_MS
        ));
        let taken: Vec<i16> = {
            let mut samples = lock(shared)?;
            let take = samples.len();
            samples.drain(..take).collect()
        };
        let captured = resample(&taken, rate, crate::voice::vad::VAD_RATE)?;
        let mut cleaned = vec![0i16; captured.len().max(1)];
        processing
            .process_capture_i16(&captured, &mut cleaned)
            .map_err(|error| AppError::Generic {
                message: format!("The echo clean failed: {error}")
            })?;
        let level = cleaned
            .iter()
            .map(|s| u64::try_from(s.abs()).unwrap_or(0))
            .sum::<u64>()
            / u64::try_from(cleaned.len()).unwrap_or(1).max(1);
        pcm.extend_from_slice(&cleaned);
        total_ms += crate::voice::vad::FRAME_MS;
        if level >= crate::voice::vad::VOICE_FLOOR {
            silence_ms = 0;
        } else {
            silence_ms += crate::voice::vad::FRAME_MS;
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
pub(crate) fn echo_processing() -> sonora::AudioProcessing {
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

pub(crate) fn listen_frame(
    processing: &mut sonora::AudioProcessing,
    render: &Mutex<Vec<i16>>,
    frame: &[i16],
    rate: u32
) -> AppResult<Vec<i16>> {
    use crate::voice::vad::VAD_RATE;
    let captured = resample(frame, rate, VAD_RATE)?;
    let mut far = {
        let queue = lock(render)?;
        let wanted = (u64::from(VAD_RATE) * crate::voice::vad::FRAME_MS / 1000) as usize;
        queue
            .iter()
            .rev()
            .take(wanted)
            .copied()
            .collect::<Vec<i16>>()
    };
    {
        let mut queue = lock(render)?;
        let keep = queue.len().saturating_sub(2_000);
        queue.drain(..keep);
    }
    far.resize(
        (u64::from(VAD_RATE) * crate::voice::vad::FRAME_MS / 1000) as usize,
        0
    );
    let mut render_out = vec![0i16; far.len()];
    processing
        .process_render_i16(&far, &mut render_out)
        .map_err(|error| AppError::Generic {
            message: format!("The echo render failed: {error}")
        })?;
    let mut cleaned = vec![0i16; captured.len().max(1)];
    processing
        .process_capture_i16(&captured, &mut cleaned)
        .map_err(|error| AppError::Generic {
            message: format!("The echo clean failed: {error}")
        })?;
    Ok(cleaned)
}

/// The mean absolute sample of a frame.
pub(crate) fn frame_level(samples: &[i16]) -> u64 {
    samples
        .iter()
        .map(|s| u64::try_from(s.abs()).unwrap_or(0))
        .sum::<u64>()
        / u64::try_from(samples.len()).unwrap_or(1).max(1)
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
    device: &cpal::Device,
    render: &std::sync::Mutex<Vec<i16>>,
    ended: &std::sync::atomic::AtomicBool,
    barge: &std::sync::atomic::AtomicBool,
    delay_ms: i32
) -> AppResult<Option<Recording>> {
    use std::sync::atomic::Ordering;

    use crate::voice::vad::{FRAME_MS, VAD_RATE};
    let mut processing = echo_processing();
    let config = device
        .default_input_config()
        .map_err(|error| device_error("microphone", &error))?;
    let rate = config.sample_rate();
    let channels = usize::from(config.channels());
    let shared: Arc<Mutex<Vec<i16>>> = Arc::new(Mutex::new(Vec::new()));
    let stream_samples = Arc::clone(&shared);
    let stream = device
        .build_input_stream(
            cpal::StreamConfig {
                channels:    config.channels(),
                sample_rate: rate,
                buffer_size: BufferSize::Default
            },
            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                if let Ok(mut samples) = stream_samples.lock() {
                    samples.extend(downmix(data, channels));
                }
            },
            move |error| {
                crate::cli::output::warn(&format!("The microphone skipped a stretch: {error}"));
            },
            None
        )
        .map_err(|error| device_error("microphone", &error))?;
    stream
        .play()
        .map_err(|error| device_error("microphone", &error))?;
    let frame_samples = frame_sample_count(rate);
    let mut frame: Vec<i16> = Vec::with_capacity(frame_samples);
    let mut hot_ms = 0u64;
    processing
        .set_stream_delay_ms(delay_ms)
        .map_err(|error| AppError::Generic {
            message: format!("The echo delay refused: {error}")
        })?;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(FRAME_MS));
        if ended.load(Ordering::Relaxed) && !barge.load(Ordering::Relaxed) {
            drop(stream);
            return Ok(None);
        }
        let taken: Vec<i16> = {
            let mut samples = lock(&shared)?;
            let take = (frame_samples - frame.len()).min(samples.len());
            samples.drain(..take).collect()
        };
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
                crate::cli::output::warn(&format!("The speaker skipped a stretch: {error}"));
            },
            None
        )
        .map_err(|error| device_error("speaker", &error))?;
    stream
        .play()
        .map_err(|error| device_error("speaker", &error))?;
    for chunk in chunks {
        let pcm = chunk?;
        let samples: Vec<i16> = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();
        let expanded = expand(&resample(&samples, SPEECH_RATE, rate)?, channels);
        lock(&queue)?.extend(expanded);
    }
    let render_ms = u64::try_from(lock(&queue)?.len()).unwrap_or(0) * 1000
        / u64::from(rate * u32::try_from(channels).unwrap_or(1));
    for _ in 0..(render_ms / 50 + 120) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if lock(&queue)?.is_empty() {
            break;
        }
    }
    Ok(())
}

/// The mono samples carried to every channel of the device.
#[must_use]
pub fn expand(samples: &[i16], channels: usize) -> Vec<i16> {
    if channels <= 1 {
        return samples.to_vec();
    }
    samples
        .iter()
        .flat_map(|sample| std::iter::repeat_n(*sample, channels))
        .collect()
}

/// Fold the samples from one rate to another, by `rubato`.
///
/// The FFT resampler applies an anti-aliasing window, so the speech
/// spectrum survives the fold: the transcription model and the speaker
/// hear the same voice the microphone captured, not a thinned copy of
/// it.
///
/// # Errors
///
/// Returns an error when the resampler cannot be built or the buffers
/// cannot be processed.
pub fn resample(samples: &[i16], from: u32, to: u32) -> AppResult<Vec<i16>> {
    if from == to || samples.is_empty() {
        return Ok(samples.to_vec());
    }
    let mut resampler = rubato::Fft::<f32>::new(
        usize::try_from(from).unwrap_or(1),
        usize::try_from(to).unwrap_or(1),
        RESAMPLE_CHUNK,
        1,
        rubato::FixedSync::Both
    )
    .map_err(|error| AppError::Generic {
        message: format!("The resampler {from} → {to} failed to build: {error}")
    })?;
    let input = InterleavedOwned::new_from(
        samples
            .iter()
            .map(|sample| f32::from(*sample) / f32::from(i16::MAX))
            .collect(),
        1,
        samples.len()
    )
    .map_err(|error| AppError::Generic {
        message: format!("The resampler input buffer failed: {error}")
    })?;
    let output = resampler
        .process_all(&input, input.frames(), None)
        .map_err(|error| AppError::Generic {
            message: format!("The resampler {from} → {to} failed: {error}")
        })?;
    Ok(output
        .take_data()
        .iter()
        .map(|sample| {
            let scaled = (*sample * f32::from(i16::MAX))
                .round()
                .clamp(f32::from(i16::MIN), f32::from(i16::MAX));
            scaled.to_i16().unwrap_or(0)
        })
        .collect())
}

/// Average the channels of one interleaved stretch down to mono.
#[must_use]
pub fn downmix(data: &[i16], channels: usize) -> Vec<i16> {
    if channels <= 1 {
        return data.to_vec();
    }
    data.chunks_exact(channels)
        .map(|frame| {
            let sum: i64 = frame.iter().map(|sample| i64::from(*sample)).sum();
            let average = i64::clamp(
                sum / i64::try_from(channels).unwrap_or(1),
                i64::from(i16::MIN),
                i64::from(i16::MAX)
            );
            i16::try_from(average).unwrap_or(0)
        })
        .collect()
}

/// The samples of one detector frame at the device's rate.
pub(crate) fn frame_sample_count(rate: u32) -> usize {
    let count = u64::from(rate) * 30 / 1000;
    usize::try_from(count).unwrap_or(480)
}

/// The default input device of the host.
fn input_device() -> AppResult<cpal::Device> {
    cpal::default_host()
        .default_input_device()
        .ok_or_else(|| device_missing("microphone"))
}

/// The chosen input device: the named one or the host's default.
///
/// # Arguments
///
/// * `preference` — a name fragment the input's name must carry; empty takes
///   the default.
///
/// # Errors
///
/// Returns an error when the host has no input device.
pub fn input_device_for(preference: &str) -> AppResult<(cpal::Device, String)> {
    let host = cpal::default_host();
    if !preference.is_empty() {
        let lower = preference.to_lowercase();
        for device in host.input_devices().into_iter().flatten() {
            let name = device_name(&device);
            if name.to_lowercase().contains(&lower) {
                return Ok((device, name));
            }
        }
    }
    let device = input_device()?;
    let name = device_name(&device);
    Ok((device, name))
}

/// The chosen output device: the named one or the host's default.
///
/// # Arguments
///
/// * `preference` — a name fragment the output's name must carry; empty takes
///   the default.
///
/// # Errors
///
/// Returns an error when the host has no output device.
pub fn output_device_for(preference: &str) -> AppResult<(cpal::Device, String)> {
    let host = cpal::default_host();
    if !preference.is_empty() {
        let lower = preference.to_lowercase();
        for device in host.output_devices().into_iter().flatten() {
            if device_name(&device).to_lowercase().contains(&lower) {
                let name = device_name(&device);
                return Ok((device, name));
            }
        }
    }
    let device = host
        .default_output_device()
        .ok_or_else(|| device_missing("speaker"))?;
    let name = device_name(&device);
    Ok((device, name))
}

/// The name a device carries, `unknown` when the host refuses it.
#[must_use]
pub fn device_name(device: &cpal::Device) -> String {
    device.description().map_or_else(
        |_| "unknown".to_string(),
        |description| description.name().to_string()
    )
}

/// The names of every input and output device the host has.
#[must_use]
pub fn list_devices() -> (Vec<String>, Vec<String>) {
    let host = cpal::default_host();
    let inputs = host.input_devices().map_or_else(
        |_| Vec::new(),
        |devices| devices.map(|device| device_name(&device)).collect()
    );
    let outputs = host.output_devices().map_or_else(
        |_| Vec::new(),
        |devices| devices.map(|device| device_name(&device)).collect()
    );
    (inputs, outputs)
}

/// The default output device of the host.
fn output_device() -> AppResult<cpal::Device> {
    cpal::default_host()
        .default_output_device()
        .ok_or_else(|| device_missing("speaker"))
}

/// Lock a shared sample queue, naming the failure.
pub(crate) fn lock<T>(shared: &Mutex<T>) -> AppResult<std::sync::MutexGuard<'_, T>> {
    shared.lock().map_err(|_| AppError::Generic {
        message: "The audio stream locked up.".to_string()
    })
}

fn device_missing(what: &str) -> AppError {
    AppError::Generic {
        message: format!("No {what} is on the machine.")
    }
}

pub(crate) fn device_error(what: &str, error: &impl std::fmt::Display) -> AppError {
    AppError::Generic {
        message: format!("The {what} did not answer: {error}")
    }
}
