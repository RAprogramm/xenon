// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The voice path that runs while a person speaks: the capture fold to the
//! detector rate, the speech gate, and the playback fold to the speaker.
//!
//! The capture loop runs these steps once per 30 ms frame, so a step that
//! grows past its frame budget makes the microphone fall behind.

use std::{f64::consts::TAU, iter::repeat_n};

use divan::{Bencher, black_box};
use num_traits::ToPrimitive;
use xenon_voice::{
    audio::{SPEECH_RATE, downmix, resample},
    vad::{FRAME_MS, SpeechGate, VAD_RATE, to_vad_rate}
};

fn main() {
    divan::main();
}

/// The rates the capture devices answer at.
const DEVICE_RATES: [u32; 2] = [44_100, 48_000];

/// One chunk of the speech model's streaming PCM, in milliseconds.
const SPEECH_CHUNK_MS: u64 = 100;

/// A voice-like signal: a 150 Hz fundamental with two harmonics under a
/// 4 Hz syllable envelope, at half of full scale, on every channel.
fn voice(rate: u32, ms: u64, channels: usize) -> Vec<i16> {
    let frames = u32::try_from(u64::from(rate) * ms / 1_000).unwrap_or(0);
    (0..frames)
        .flat_map(|index| {
            let t = f64::from(index) / f64::from(rate);
            let envelope = 0.5 * (1.0 - (TAU * 4.0 * t).cos());
            let tone = [(150.0_f64, 0.6_f64), (300.0, 0.3), (450.0, 0.1)]
                .iter()
                .fold(0.0, |sum, &(hz, gain)| {
                    gain.mul_add((TAU * hz * t).sin(), sum)
                });
            let sample = (tone * envelope * 16_000.0).round().to_i16().unwrap_or(0);
            repeat_n(sample, channels)
        })
        .collect()
}

/// A speech gate with the bundled model loaded.
fn speech_gate() -> SpeechGate {
    match SpeechGate::new() {
        Ok(gate) => gate,
        Err(error) => panic!("the speech gate failed to load: {error}")
    }
}

/// One capture frame folded from the device rate to the detector rate.
#[divan::bench(args = DEVICE_RATES)]
fn capture_frame_to_vad_rate(bencher: Bencher, rate: u32) {
    let frame = voice(rate, FRAME_MS, 1);
    bencher.bench_local(|| to_vad_rate(black_box(&frame), black_box(rate)));
}

/// One stereo capture frame averaged down to mono.
#[divan::bench(args = DEVICE_RATES)]
fn capture_frame_downmix(bencher: Bencher, rate: u32) {
    let frame = voice(rate, FRAME_MS, 2);
    bencher.bench_local(|| downmix(black_box(&frame), black_box(2)));
}

/// One second of speech through a fresh speech gate, frame by frame, the
/// way a capture turn feeds it.
#[divan::bench]
fn speech_gate_one_second(bencher: Bencher) {
    let speech = voice(VAD_RATE, 1_000, 1);
    let frame_samples = usize::try_from(u64::from(VAD_RATE) * FRAME_MS / 1_000).unwrap_or(480);
    bencher
        .with_inputs(speech_gate)
        .bench_local_values(|mut gate| {
            speech
                .chunks(frame_samples)
                .filter(|frame| gate.gate(black_box(frame)))
                .count()
        });
}

/// One chunk of the speech model's PCM folded to the speaker's rate.
#[divan::bench(args = DEVICE_RATES)]
fn speech_chunk_to_device_rate(bencher: Bencher, rate: u32) {
    let chunk = voice(SPEECH_RATE, SPEECH_CHUNK_MS, 1);
    bencher.bench_local(|| resample(black_box(&chunk), SPEECH_RATE, black_box(rate)));
}
