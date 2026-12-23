// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The devices of the host: the microphone, the speaker, and their
//! names, plus the WAV files the recordings live in.

use std::sync::{Arc, Mutex};

use cpal::{
    BufferSize,
    traits::{DeviceTrait, HostTrait, StreamTrait}
};

use super::{Recording, render::downmix};
use crate::{AppError, AppResult, warn};

/// The microphone stream and the buffer it fills: the rate, the stream,
/// and the shared samples.
pub type MicFeed = (u32, cpal::Stream, Arc<Mutex<Vec<i16>>>);

/// The default input device of the host.
fn input_device() -> AppResult<cpal::Device> {
    cpal::default_host()
        .default_input_device()
        .ok_or_else(|| device_missing("microphone"))
}

/// The microphone stream that fills a shared sample buffer, downmixed
/// to mono at the device's own rate.
///
/// # Errors
///
/// Returns an error when the host has no input device or the device
/// refuses the stream.
pub fn open_microphone(device: &cpal::Device) -> AppResult<MicFeed> {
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
                warn(&format!("The microphone skipped a stretch: {error}"));
            },
            None
        )
        .map_err(|error| device_error("microphone", &error))?;
    stream
        .play()
        .map_err(|error| device_error("microphone", &error))?;
    Ok((rate, stream, shared))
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
pub fn input_device_for(preference: &str) -> AppResult<crate::InputDevice> {
    if !preference.is_empty()
        && let Some(found) = input_matching(cpal::default_host().input_devices(), preference)
    {
        return Ok(found);
    }
    let device = input_device()?;
    let name = cpal_device_name(&device);
    Ok(crate::InputDevice {
        device,
        name
    })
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
pub fn output_name_for(preference: &str) -> AppResult<String> {
    if !preference.is_empty()
        && let Some(found) = output_matching(cpal::default_host().output_devices(), preference)
    {
        return Ok(found);
    }
    let device = output_device()?;
    Ok(cpal_device_name(&device))
}

/// The first device whose name carries the fragment, when one does.
fn input_matching(
    devices: Result<impl Iterator<Item = cpal::Device>, cpal::Error>,
    preference: &str
) -> Option<crate::InputDevice> {
    let lower = preference.to_lowercase();
    for device in devices.into_iter().flatten() {
        let name = cpal_device_name(&device);
        if name.to_lowercase().contains(&lower) {
            return Some(crate::InputDevice {
                device,
                name
            });
        }
    }
    None
}

fn output_matching(
    devices: Result<impl Iterator<Item = cpal::Device>, cpal::Error>,
    preference: &str
) -> Option<String> {
    let lower = preference.to_lowercase();
    for device in devices.into_iter().flatten() {
        let name = cpal_device_name(&device);
        if name.to_lowercase().contains(&lower) {
            return Some(name);
        }
    }
    None
}

/// The name a device carries, `unknown` when the host refuses it.
#[must_use]
pub fn device_name(device: &crate::InputDevice) -> String {
    device.name().to_string()
}

fn cpal_device_name(device: &cpal::Device) -> String {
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
        |devices| devices.map(|device| cpal_device_name(&device)).collect()
    );
    let outputs = host.output_devices().map_or_else(
        |_| Vec::new(),
        |devices| devices.map(|device| cpal_device_name(&device)).collect()
    );
    (inputs, outputs)
}

/// The default output device of the host.
pub fn output_device() -> AppResult<cpal::Device> {
    cpal::default_host()
        .default_output_device()
        .ok_or_else(|| device_missing("speaker"))
}

fn device_missing(what: &str) -> AppError {
    AppError::Generic {
        message: format!("No {what} is on the machine.")
    }
}

pub fn device_error(what: &str, error: &impl std::fmt::Display) -> AppError {
    AppError::Generic {
        message: format!("The {what} did not answer: {error}")
    }
}

/// Write the recording as a WAV file, mono 16-bit.
///
/// # Arguments
///
/// * `path` — the file to write.
/// * `recorded` — the recording to write.
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub fn write_wav(path: &std::path::Path, recorded: &Recording) -> AppResult<()> {
    let refused = |error: hound::Error| AppError::Generic {
        message: format!("The recording cannot be written: {error}")
    };
    let spec = hound::WavSpec {
        channels:        1,
        sample_rate:     recorded.sample_rate,
        bits_per_sample: 16,
        sample_format:   hound::SampleFormat::Int
    };
    let mut writer = hound::WavWriter::create(path, spec).map_err(refused)?;
    for sample in &recorded.samples {
        writer.write_sample(*sample).map_err(refused)?;
    }
    writer.finalize().map_err(refused)?;
    Ok(())
}

/// Read a mono 16-bit WAV file as a recording.
///
/// # Arguments
///
/// * `path` — the file to read.
///
/// # Errors
///
/// Returns an error when the file cannot be read.
pub fn read_wav(path: &std::path::Path) -> AppResult<Recording> {
    let refused = |error: hound::Error| AppError::Generic {
        message: format!("The recording cannot be read: {error}")
    };
    let mut reader = hound::WavReader::open(path).map_err(refused)?;
    let sample_rate = reader.spec().sample_rate;
    let samples = reader
        .samples::<i16>()
        .collect::<Result<Vec<i16>, _>>()
        .map_err(refused)?;
    Ok(Recording {
        samples,
        sample_rate
    })
}
