// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Folding the samples between rates and channel counts.

use std::iter::repeat_n;

use audioadapter::Adapter as _;
use audioadapter_buffers::owned::InterleavedOwned;
use num_traits::ToPrimitive;
use rubato::Resampler;

use crate::{AppError, AppResult};

/// The resampler's chunk hint; `process_all_into_buffer` buffers any
/// length around it.
const RESAMPLE_CHUNK: usize = 1_024;

/// The mono samples carried to every channel of the device.
#[must_use]
pub fn expand(samples: &[i16], channels: usize) -> Vec<i16> {
    if channels <= 1 {
        return samples.to_vec();
    }
    samples
        .iter()
        .flat_map(|sample| repeat_n(*sample, channels))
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
