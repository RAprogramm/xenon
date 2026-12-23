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
    collections::VecDeque,
    mem::take,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc
    },
    thread::sleep,
    time::Duration
};

use crate::{
    AppError, AppResult, audio,
    vad::{Endpointer, FRAME_MS, SpeechGate, TurnState, VAD_RATE},
    warn
};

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
/// What the frame loop needs for its whole life.
struct Context {
    links:          Links,
    sender:         mpsc::SyncSender<Event>,
    min_record_ms:  u64,
    end_silence_ms: u64
}

/// # Notes
///
/// - The canceller runs on every frame: an empty reference subtracts nothing,
///   so the turn is only ever damped by the echo it is told about, never by the
///   speaker's voice.
/// - A frame reaches a consumer only by ownership: [`FrameStore::take_frame`]
///   empties the store in the same step, so a full frame can never be processed
///   as an empty buffer however the loop below is edited.
fn run(shared: &Arc<Mutex<Vec<i16>>>, rate: u32, context: Context) {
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
struct RenderWatch {
    last_len: usize,
    stale_ms: u64
}

impl RenderWatch {
    /// Fold one frame of the render queue; whether the reference still
    /// describes what the speaker is playing.
    const fn watch(&mut self, speaking: bool, len: usize) -> bool {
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
const REFERENCE_STALE_MS: u64 = 480;

/// The frame store of the listener loop.
///
/// It fills from the microphone up to one frame, hands the frame out by
/// ownership, and takes it back afterwards for its capacity. While a frame
/// is out, the store is empty by construction: the only way to hold a frame
/// is to have taken it, so a consumer can never find the buffer emptied
/// underneath it.
struct FrameStore {
    samples:       Vec<i16>,
    frame_samples: usize
}

impl FrameStore {
    fn new(frame_samples: usize) -> Self {
        Self {
            samples: Vec::with_capacity(frame_samples),
            frame_samples
        }
    }

    /// Fill the store from the microphone buffer, up to one full frame.
    fn fill(&mut self, shared: &Arc<Mutex<Vec<i16>>>) {
        let room = self.frame_samples - self.samples.len();
        self.samples
            .extend_from_slice(&audio::take_samples(shared, room));
    }

    /// Whether one full frame has accumulated.
    const fn ready(&self) -> bool {
        self.samples.len() >= self.frame_samples
    }

    /// Take the accumulated frame out; the store is left empty.
    fn take_frame(&mut self) -> Vec<i16> {
        take(&mut self.samples)
    }

    /// Return a processed frame to the store, emptied, for its capacity.
    fn recycle(&mut self, mut frame: Vec<i16>) {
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
const RECENT_FRAMES: usize = 67;

#[cfg(test)]
mod tests {
    use std::{
        env::temp_dir,
        sync::{Arc, Mutex, mpsc::channel},
        time::Duration
    };

    use super::{Event, FrameStore, IDLE, Links, Listener, RenderWatch, SPEAKING};
    use crate::audio::{echo_processing, listen_frame};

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
        let stale_after = super::REFERENCE_STALE_MS / super::FRAME_MS;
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
        let stale_after = super::REFERENCE_STALE_MS / super::FRAME_MS;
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
