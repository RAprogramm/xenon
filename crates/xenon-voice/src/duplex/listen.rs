// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The listening machinery of the duplex: the frame loop, the frame
//! store, the render watchdog, and the capture of a person talking over
//! the reply.

use std::{
    collections::VecDeque,
    mem::take,
    sync::{Arc, Mutex, atomic::Ordering, mpsc},
    thread::sleep,
    time::Duration
};

use crate::{
    audio,
    duplex::{Event, Links, SPEAKING},
    vad::{Endpointer, FRAME_MS, SpeechGate, TurnState, VAD_RATE},
    warn
};

/// What the frame loop needs for its whole life.
pub(super) struct Context {
    pub(super) links:          Links,
    pub(super) sender:         mpsc::SyncSender<Event>,
    pub(super) min_record_ms:  u64,
    pub(super) end_silence_ms: u64
}

/// # Notes
///
/// - The canceller runs on every frame: an empty reference subtracts nothing,
///   so the turn is only ever damped by the echo it is told about, never by the
///   speaker's voice.
/// - A frame reaches a consumer only by ownership: [`FrameStore::take_frame`]
///   empties the store in the same step, so a full frame can never be processed
///   as an empty buffer however the loop below is edited.
pub(super) fn run(shared: &Arc<Mutex<Vec<i16>>>, rate: u32, context: Context) {
    let Context {
        links,
        sender,
        min_record_ms,
        end_silence_ms
    } = context;
    let mut processing = audio::echo_processing();
    let mut gate = match SpeechGate::new() {
        Ok(gate) => gate,
        Err(error) => {
            warn(&format!("The listener stops: {error}"));
            return;
        }
    };
    let mut endpointer = Endpointer::with_timing(min_record_ms, end_silence_ms);
    let mut store = FrameStore::new(audio::frame_sample_count(rate));
    let mut pcm: Vec<i16> = Vec::new();
    let mut over = OverTalk::default();
    let mut watch = RenderWatch::default();
    loop {
        sleep(Duration::from_millis(FRAME_MS));
        store.fill(shared);
        if !store.ready() {
            continue;
        }
        let frame = store.take_frame();
        let mode = links.mode.load(Ordering::Relaxed);
        let render_len = links.render.lock().map_or(0, |queue| queue.len());
        if !watch.watch(mode == SPEAKING, render_len)
            && let Ok(mut queue) = links.render.lock()
        {
            queue.clear();
        }
        if mode == SPEAKING {
            if let Ok(cleaned) = audio::listen_frame(&mut processing, &links.render, &frame, rate)
            {
                over.frame(&links, &cleaned, &sender);
            }
        } else if let Ok(mono) = audio::listen_frame(&mut processing, &links.render, &frame, rate)
        {
            pcm.extend_from_slice(&mono);
            let state = endpointer.feed_frame(gate.gate(&mono));
            if matches!(state, TurnState::Ended) {
                endpointer = Endpointer::with_timing(min_record_ms, end_silence_ms);
                let _ = sender.send(Event::Turn(audio::Recording {
                    samples:     take(&mut pcm),
                    sample_rate: VAD_RATE
                }));
            }
        }
        store.recycle(frame);
    }
}

/// The watchdog that retires a render reference the player no longer feeds.
///
/// The canceller is told what the speaker plays, and it only cancels what
/// matches that reference. A reference that stops growing is audio that is
/// already over; feeding its tail frame after frame tells the canceller the
/// reply is still playing and blurs the alignment of the next one. Once the
/// queue sits unchanged long enough for the room to settle, the reference
/// is stale and the listener clears it.
#[derive(Default)]
pub struct RenderWatch {
    last_len: usize,
    stale_ms: u64
}

impl RenderWatch {
    /// Fold one frame of the render queue; whether the reference still
    /// describes what the speaker is playing.
    pub const fn watch(&mut self, speaking: bool, len: usize) -> bool {
        if speaking || len != self.last_len {
            self.stale_ms = 0;
        } else {
            self.stale_ms += FRAME_MS;
        }
        self.last_len = len;
        self.stale_ms < REFERENCE_STALE_MS
    }
}

/// How long the render queue may sit unchanged before its tail counts as
/// a reference no longer playing: long enough for the room's tail to ring
/// out, short enough that the next reply aligns on a fresh reference.
pub(super) const REFERENCE_STALE_MS: u64 = 480;

/// The frame store of the listener loop.
///
/// It fills from the microphone up to one frame, hands the frame out by
/// ownership, and takes it back afterwards for its capacity. While a frame
/// is out, the store is empty by construction: the only way to hold a frame
/// is to have taken it, so a consumer can never find the buffer emptied
/// underneath it.
pub struct FrameStore {
    pub samples:   Vec<i16>,
    frame_samples: usize
}

impl FrameStore {
    pub fn new(frame_samples: usize) -> Self {
        Self {
            samples: Vec::with_capacity(frame_samples),
            frame_samples
        }
    }

    /// Fill the store from the microphone buffer, up to one full frame.
    pub fn fill(&mut self, shared: &Arc<Mutex<Vec<i16>>>) {
        let room = self.frame_samples - self.samples.len();
        self.samples
            .extend_from_slice(&audio::take_samples(shared, room));
    }

    /// Whether one full frame has accumulated.
    pub const fn ready(&self) -> bool {
        self.samples.len() >= self.frame_samples
    }

    /// Take the accumulated frame out; the store is left empty.
    pub fn take_frame(&mut self) -> Vec<i16> {
        take(&mut self.samples)
    }

    /// Return a processed frame to the store, emptied, for its capacity.
    pub fn recycle(&mut self, mut frame: Vec<i16>) {
        frame.clear();
        self.samples = frame;
    }
}

/// The capture of a person talking over the reply.
///
/// The recent cleaned frames roll in a small ring, so the syllables said
/// before the onset fired are not lost; the capture closes on the
/// speaker's own silence, or at the cap however it went.
#[derive(Default)]
struct OverTalk {
    /// The cleaned samples collected since the onset.
    pcm:         Vec<i16>,
    /// The frames kept rolling before the onset.
    recent:      VecDeque<Vec<i16>>,
    /// How long the residual has been over the floor.
    onset_ms:    u64,
    /// How long the capture has heard the speaker's silence.
    silence_ms:  u64,
    /// How long the capture has run however it went.
    captured_ms: u64
}

impl OverTalk {
    /// Fold one cleaned frame while the reply streams.
    fn frame(&mut self, links: &Links, cleaned: &[i16], sender: &mpsc::SyncSender<Event>) {
        let level = audio::frame_level(cleaned);
        if !links.barge.load(Ordering::Relaxed) {
            self.recent.push_back(cleaned.to_vec());
            if self.recent.len() > RECENT_FRAMES {
                self.recent.pop_front();
            }
            if level >= audio::BARGE_FLOOR {
                self.onset_ms += FRAME_MS;
                if self.onset_ms >= audio::BARGE_ONSET_MS {
                    links.barge.store(true, Ordering::Relaxed);
                    self.pcm.extend(self.recent.iter().flatten().copied());
                    self.recent.clear();
                    self.captured_ms = self.pcm.len() as u64 * 1_000 / u64::from(VAD_RATE);
                    self.silence_ms = 0;
                }
            } else {
                self.onset_ms = 0;
            }
            return;
        }
        self.pcm.extend_from_slice(cleaned);
        self.captured_ms = self.pcm.len() as u64 * 1_000 / u64::from(VAD_RATE);
        if level >= audio::BARGE_FLOOR {
            self.silence_ms = 0;
        } else {
            self.silence_ms += FRAME_MS;
        }
        if self.silence_ms >= audio::BARGE_END_SILENCE_MS
            || self.captured_ms >= audio::BARGE_MAX_MS
        {
            let _ = sender.send(Event::Turn(audio::Recording {
                samples:     take(&mut self.pcm),
                sample_rate: VAD_RATE
            }));
            links.barge.store(false, Ordering::Relaxed);
            self.silence_ms = 0;
            self.captured_ms = 0;
        }
    }
}

/// The frames of cleaned audio kept rolling while the assistant speaks,
/// so an interruption keeps the syllables said before the onset fired.
pub(super) const RECENT_FRAMES: usize = 67;
