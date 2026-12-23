// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The frame-sized helpers: the mean level, the frame sample count, the
//! queue lock, and the shared-buffer drain.

use std::sync::Mutex;

use crate::{AppError, AppResult};

/// The mean absolute sample of a frame.
pub fn frame_level(samples: &[i16]) -> u64 {
    samples
        .iter()
        .map(|s| u64::try_from(s.abs()).unwrap_or(0))
        .sum::<u64>()
        / u64::try_from(samples.len()).unwrap_or(1).max(1)
}

/// The samples of one detector frame at the device's rate.
pub fn frame_sample_count(rate: u32) -> usize {
    let count = u64::from(rate) * 30 / 1000;
    usize::try_from(count).unwrap_or(480)
}

/// Lock a shared sample queue, naming the failure.
pub fn lock<T>(shared: &Mutex<T>) -> AppResult<std::sync::MutexGuard<'_, T>> {
    shared.lock().map_err(|_| AppError::Generic {
        message: "The audio stream locked up.".to_string()
    })
}

/// Drain up to `room` samples from the shared microphone buffer.
pub fn take_samples(shared: &Mutex<Vec<i16>>, room: usize) -> Vec<i16> {
    let Ok(mut samples) = lock(shared) else {
        return Vec::new();
    };
    let take = room.min(samples.len());
    samples.drain(..take).collect()
}

/// The most audio the queue holds ahead of the speaker, in milliseconds:
/// the model renders faster than the speaker plays, and without a cap
/// the whole reply would pile up in memory before it is heard.
pub const QUEUE_MS: u64 = 10_000;
