// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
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
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc
    },
    time::Duration
};

use cpal::traits::{DeviceTrait, StreamTrait};

use crate::{
    error::{AppError, AppResult},
    voice::{
        audio,
        vad::{Endpointer, FRAME_MS, SpeechGate, TurnState, VAD_RATE}
    }
};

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
    device: &cpal::Device,
    min_record_ms: u64,
    end_silence_ms: u64
) -> AppResult<Listener> {
    let config = device
        .default_input_config()
        .map_err(|error| audio::device_error("microphone", &error))?;
    let rate = config.sample_rate();
    let channels = usize::from(config.channels());
    let shared: Arc<Mutex<Vec<i16>>> = Arc::new(Mutex::new(Vec::new()));
    let stream_shared = Arc::clone(&shared);
    let stream = device
        .build_input_stream(
            cpal::StreamConfig {
                channels:    config.channels(),
                sample_rate: rate,
                buffer_size: cpal::BufferSize::Default
            },
            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                if let Ok(mut samples) = stream_shared.lock() {
                    samples.extend(audio::downmix(data, channels));
                }
            },
            move |error| {
                crate::cli::output::warn(&format!("The microphone skipped a stretch: {error}"));
            },
            None
        )
        .map_err(|error| audio::device_error("microphone", &error))?;
    stream
        .play()
        .map_err(|error| audio::device_error("microphone", &error))?;
    let links = Links {
        mode:   Arc::new(AtomicU8::new(IDLE)),
        barge:  Arc::new(AtomicBool::new(false)),
        render: Arc::new(Mutex::new(Vec::new()))
    };
    let (sender, receiver) = mpsc::channel::<Event>();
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
/// The mode decides what a frame means: in [`SPEAKING`] the cleaned
/// residual is watched for an onset and otherwise dropped — the echo of
/// the reply is never a turn — and in [`IDLE`] and [`PROCESSING`] the
/// frames build a turn the way a listener would hear one.
/// What the frame loop needs for its whole life.
struct Context {
    links:          Links,
    sender:         mpsc::Sender<Event>,
    min_record_ms:  u64,
    end_silence_ms: u64
}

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
            crate::cli::output::warn(&format!("The listener stops: {error}"));
            return;
        }
    };
    let mut endpointer = Endpointer::with_timing(min_record_ms, end_silence_ms);
    let frame_samples = audio::frame_sample_count(rate);
    let mut frame: Vec<i16> = Vec::with_capacity(frame_samples);
    let mut pcm: Vec<i16> = Vec::new();
    let mut over = OverTalk::default();
    loop {
        std::thread::sleep(Duration::from_millis(FRAME_MS));
        let taken: Vec<i16> = {
            let Ok(mut samples) = audio::lock(shared) else {
                continue;
            };
            let take = (frame_samples - frame.len()).min(samples.len());
            samples.drain(..take).collect()
        };
        frame.extend_from_slice(&taken);
        if frame.len() < frame_samples {
            continue;
        }
        let mode = links.mode.load(Ordering::Relaxed);
        let Ok(cleaned) = audio::listen_frame(&mut processing, &links.render, &frame, rate) else {
            frame.clear();
            continue;
        };
        frame.clear();
        if mode == SPEAKING {
            over.frame(&links, &cleaned, &sender);
            continue;
        }
        pcm.extend_from_slice(&cleaned);
        let state = endpointer.feed_frame(gate.gate(&cleaned));
        if matches!(state, TurnState::Ended) {
            endpointer = Endpointer::with_timing(min_record_ms, end_silence_ms);
            let _ = sender.send(Event::Turn(audio::Recording {
                samples:     std::mem::take(&mut pcm),
                sample_rate: VAD_RATE
            }));
        }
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
    fn frame(&mut self, links: &Links, cleaned: &[i16], sender: &mpsc::Sender<Event>) {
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
                samples:     std::mem::take(&mut self.pcm),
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
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicU8}
        },
        time::Duration
    };

    use super::{Event, IDLE, Links, Listener, SPEAKING};

    #[test]
    fn the_modes_are_distinct() {
        assert_ne!(IDLE, SPEAKING);
        assert_ne!(SPEAKING, super::PROCESSING);
    }

    #[test]
    fn a_turn_handed_over_the_channel_arrives() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let listener = Listener {
            links:  Links {
                mode:   Arc::new(AtomicU8::new(IDLE)),
                barge:  Arc::new(AtomicBool::new(false)),
                render: Arc::new(Mutex::new(Vec::new()))
            },
            events: receiver
        };
        sender
            .send(Event::Turn(crate::voice::audio::Recording {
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
        let (_sender, receiver) = std::sync::mpsc::channel();
        let listener = Listener {
            links:  Links {
                mode:   Arc::new(AtomicU8::new(IDLE)),
                barge:  Arc::new(AtomicBool::new(false)),
                render: Arc::new(Mutex::new(Vec::new()))
            },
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
