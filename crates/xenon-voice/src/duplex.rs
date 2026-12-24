// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The always-open listener: one thread keeps the microphone, the echo
//! canceller and the state of the conversation together, so the
//! assistant listens while it speaks and while it thinks.
//!
//! While the reply streams, its exact played samples ride in as the
//! render signal and the canceller subtracts them from the capture: the
//! assistant's own echo never becomes a turn. A residual that rises
//! over the room and holds is a person talking over the answer — the
//! flag goes up, the playback stops, and the words land as the next
//! turn once the speaker falls silent. The frames just before the
//! onset are kept, so the first syllable of an interruption survives.
//! While the model works, the turn is captured as usual and answered
//! right after the reply.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc
    },
    time::Duration
};

use crate::{AppError, AppResult, audio};

mod listen;

use listen::{Context, run};

/// The most completed turns wait for the conversation loop at once.
///
/// The channel stays bounded: a consumer that stalls — a long
/// transcription, a hung request — must not let the listener collect
/// whole recordings in memory. The listener drops the turn when the
/// queue is full and the room keeps going.
const MAXB: usize = 8;

/// The conversation is quiet: turns are welcome.
pub const IDLE: u8 = 0;

/// The reply is streaming: only a person talking over counts.
pub const SPEAKING: u8 = 1;

/// The model is working: turns are welcome and answered after the reply.
pub const PROCESSING: u8 = 2;

/// One thing the listener learned.
#[derive(Debug)]
pub enum Event {
    /// A completed turn, ready for the transcription.
    Turn(audio::Recording)
}

/// The shared handles the player and the conversation loop hold.
#[derive(Clone)]
pub struct Links {
    /// The mode of the conversation: [`IDLE`], [`SPEAKING`] or
    /// [`PROCESSING`].
    pub mode:   Arc<AtomicU8>,
    /// Set the moment a person starts talking over the reply.
    pub barge:  Arc<AtomicBool>,
    /// The samples the speaker plays, at the speech rate.
    pub render: Arc<Mutex<Vec<i16>>>
}

impl Links {
    /// The links a conversation starts with: idle, no barge-in, nothing
    /// rendered yet.
    fn idle() -> Self {
        Self {
            mode:   Arc::new(AtomicU8::new(IDLE)),
            barge:  Arc::new(AtomicBool::new(false)),
            render: Arc::new(Mutex::new(Vec::new()))
        }
    }
}

/// The listener handle the conversation loop holds.
pub struct Listener {
    links:  Links,
    events: mpsc::Receiver<Event>
}

impl Listener {
    /// The next completed turn, waiting up to `wait` for it.
    ///
    /// # Returns
    ///
    /// `Ok(None)` when the wait ran out; the caller decides what a
    /// silence means.
    ///
    /// # Errors
    ///
    /// Returns an error when the listener thread is gone.
    pub fn turn(&self, wait: Option<Duration>) -> AppResult<Option<audio::Recording>> {
        let event = match wait {
            Some(wait) => match self.events.recv_timeout(wait) {
                Ok(event) => event,
                Err(mpsc::RecvTimeoutError::Timeout) => return Ok(None),
                Err(error) => {
                    return Err(AppError::Generic {
                        message: format!("The listener stopped: {error}")
                    });
                }
            },
            None => self.events.recv().map_err(|error| AppError::Generic {
                message: format!("The listener stopped: {error}")
            })?
        };
        match event {
            Event::Turn(recording) => Ok(Some(recording))
        }
    }

    /// A turn that already completed, if any.
    #[must_use]
    pub fn try_turn(&self) -> Option<audio::Recording> {
        match self.events.try_recv() {
            Ok(Event::Turn(recording)) => Some(recording),
            _ => None
        }
    }

    /// The shared handles for the player and the mode switches.
    #[must_use]
    pub fn links(&self) -> Links {
        self.links.clone()
    }

    /// Put the conversation into a mode.
    pub fn set_mode(&mut self, mode: u8) {
        self.links.mode.store(mode, Ordering::Relaxed);
    }
}

/// Start the listener thread over `device`.
///
/// # Arguments
///
/// * `device` — the microphone to listen over.
/// * `barge_delay_ms` — the rough age of the echo: the output buffering plus
///   the speaker's own path.
/// * `min_record_ms` — the least a turn runs, so a click is not a turn.
/// * `end_silence_ms` — the silence that ends a turn.
///
/// # Errors
///
/// Returns an error when the device refuses the stream.
pub fn start(
    device: &super::InputDevice,
    min_record_ms: u64,
    end_silence_ms: u64
) -> AppResult<Listener> {
    let (rate, stream, shared) = audio::open_microphone(device.cpal())?;
    let links = Links::idle();
    let (sender, receiver) = mpsc::sync_channel(MAXB);
    let thread_links = links.clone();
    let context = Context {
        links: thread_links,
        sender,
        min_record_ms,
        end_silence_ms
    };
    std::thread::Builder::new()
        .name("xenon-voice-listener".to_string())
        .spawn(move || {
            let _stream = stream;
            run(&shared, rate, context);
        })
        .map_err(|error| AppError::Generic {
            message: format!("The listener thread failed to start: {error}")
        })?;
    Ok(Listener {
        links,
        events: receiver
    })
}

/// The frame loop: the whole listening life of the daemon.
///
/// Every frame runs through the echo canceller, in every mode: while
/// the reply plays, the cleaned residual is watched for an onset and
/// otherwise dropped; in [`IDLE`] and [`PROCESSING`] the cleaned frames
/// build a turn, so the assistant's own tail — still ringing in the
/// room after the reply stopped — never becomes a turn. A render
/// reference the player is no longer feeding is retired by
/// [`RenderWatch`], so the canceller never adapts to audio that is
/// already over.
#[cfg(test)]
mod tests {
    use std::{
        env::temp_dir,
        sync::{Arc, Mutex, mpsc::channel},
        time::Duration
    };

    use super::{
        Event, IDLE, Links, Listener, SPEAKING,
        listen::{FrameStore, REFERENCE_STALE_MS, RenderWatch}
    };
    use crate::{
        audio::{echo_processing, listen_frame},
        vad::FRAME_MS
    };

    /// A speech-like test signal: a voiced fundamental with its harmonic
    /// and a small deterministic jitter, so the chain sees something like
    /// a person talking without a file on disk.
    fn voice_like(length: usize) -> Vec<i16> {
        (0..length)
            .map(|index| {
                let t = i64::try_from(index).unwrap_or(i64::MAX);
                let fundamental = (((t / 24) % 2) * 2 - 1) * 9_000;
                let harmonic = (((t / 8) % 2) * 2 - 1) * 3_000;
                let jitter = (t.wrapping_mul(1_103_515_245) >> 18) % 512 - 256;
                fundamental + harmonic + jitter
            })
            .map(|sample| i16::try_from(sample).unwrap_or(i16::MAX))
            .collect()
    }

    #[test]
    fn the_echo_chain_runs_end_to_end_on_a_synthetic_signal() {
        let rate = 16_000;
        let frame_samples = 16_000 * 30 / 1000;
        let mixed = voice_like(frame_samples * 4);
        let echo_reference: std::sync::Mutex<Vec<i16>> = std::sync::Mutex::new(Vec::new());
        let mut processing = echo_processing();
        let mut cleaned: Vec<i16> = Vec::new();
        for chunk in mixed.chunks(frame_samples) {
            {
                let mut side = echo_reference.lock().expect("the reference unlocks");
                side.extend_from_slice(chunk);
            }
            let out = listen_frame(&mut processing, &echo_reference, chunk, rate)
                .expect("the chain runs");
            assert_eq!(out.len(), chunk.len());
            cleaned.extend_from_slice(&out);
        }
        write(temp_dir().join("echo_raw16.wav").as_path(), &mixed);
        write(temp_dir().join("echo_clean16.wav").as_path(), &cleaned);
        println!(
            "raw level {}, clean level {}",
            crate::audio::frame_level(&mixed),
            crate::audio::frame_level(&cleaned)
        );
    }

    fn write(path: &std::path::Path, samples: &[i16]) {
        let mut writer = hound::WavWriter::create(
            path,
            hound::WavSpec {
                channels:        1,
                sample_rate:     16_000,
                bits_per_sample: 16,
                sample_format:   hound::SampleFormat::Int
            }
        )
        .expect("the writer opens");
        for sample in samples {
            writer.write_sample(*sample).expect("the sample writes");
        }
        writer.finalize().expect("the writer closes");
    }

    #[test]
    fn the_watch_stays_fresh_while_the_reply_feeds_the_queue() {
        let mut watch = RenderWatch::default();
        for len in (0..2_000).step_by(480) {
            assert!(
                watch.watch(true, len),
                "a growing queue is a live reference"
            );
        }
    }

    #[test]
    fn the_watch_marks_a_reference_that_stopped_growing_stale() {
        let mut watch = RenderWatch::default();
        let stale_after = REFERENCE_STALE_MS / FRAME_MS;
        watch.watch(false, 1_500);
        for call in 1..stale_after {
            assert!(
                watch.watch(false, 1_500),
                "fresh while the tail rings, call {call}"
            );
        }
        assert!(!watch.watch(false, 1_500), "the tail is no longer playing");
    }

    #[test]
    fn the_watch_returns_to_fresh_when_a_new_reply_arrives() {
        let mut watch = RenderWatch::default();
        let stale_after = REFERENCE_STALE_MS / FRAME_MS;
        for _ in 0..stale_after {
            watch.watch(false, 1_500);
        }
        assert!(
            watch.watch(true, 1_800),
            "the new reply revives the reference"
        );
    }

    fn filled_store(samples: &[i16]) -> (FrameStore, Arc<Mutex<Vec<i16>>>) {
        let shared: Arc<Mutex<Vec<i16>>> = Arc::new(Mutex::new(samples.to_vec()));
        let mut store = FrameStore::new(samples.len());
        store.fill(&shared);
        (store, shared)
    }

    #[test]
    fn a_taken_frame_carries_exactly_what_the_microphone_delivered() {
        let (mut store, _shared) = filled_store(&[1, 2, 3, 4]);
        assert!(store.ready());
        assert_eq!(store.take_frame(), vec![1, 2, 3, 4]);
    }

    #[test]
    fn the_store_is_empty_while_a_frame_is_in_flight() {
        let (mut store, _shared) = filled_store(&[1, 2, 3, 4]);
        let frame = store.take_frame();
        assert!(!store.ready(), "the taken frame left the store empty");
        assert_eq!(frame.len(), 4);
    }

    #[test]
    fn a_recycled_frame_reuses_its_capacity_and_starts_empty() {
        let (mut store, shared) = filled_store(&[1, 2, 3, 4]);
        let frame = store.take_frame();
        store.recycle(frame);
        assert_eq!(store.samples, [] as [i16; 0]);
        assert!(store.samples.capacity() >= 4);
        store.fill(&shared);
        assert!(!store.ready(), "an emptied store fills from zero again");
    }

    #[test]
    fn the_modes_are_distinct() {
        assert_ne!(IDLE, SPEAKING);
        assert_ne!(SPEAKING, super::PROCESSING);
    }

    #[test]
    fn a_turn_handed_over_the_channel_arrives() {
        let (sender, receiver) = channel();
        let listener = Listener {
            links:  Links::idle(),
            events: receiver
        };
        sender
            .send(Event::Turn(crate::audio::Recording {
                samples:     vec![1, 2, 3],
                sample_rate: 16_000
            }))
            .expect("the channel takes the turn");
        let recording = listener.turn(Some(Duration::from_secs(1))).expect("read");
        assert_eq!(
            recording.map(|recording| recording.samples),
            Some(vec![1, 2, 3])
        );
        assert!(listener.try_turn().is_none(), "the turn is taken once");
    }

    #[test]
    fn an_empty_wait_reports_no_turn() {
        let (_sender, receiver) = channel();
        let listener = Listener {
            links:  Links::idle(),
            events: receiver
        };
        assert!(
            listener
                .turn(Some(Duration::from_millis(20)))
                .expect("read")
                .is_none()
        );
    }
}
