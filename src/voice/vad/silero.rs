// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The speech model behind the gate: Silero, run on the ONNX runtime.
//!
//! The model reads a fixed window of [`WINDOW`] samples and hands its
//! recurrent state to the next window, so a verdict hears the phrase and not
//! the frame. The weights are compiled into the binary, so the detector needs
//! no files beside the executable.

use std::sync::OnceLock;

use ort::{environment::Environment, ep, inputs, session::Session, value::Tensor};

use crate::error::{AppError, AppResult};

/// The bundled weights: the 16 kHz model, opset 16.
const MODEL: &[u8] = include_bytes!("../../../assets/silero_vad.onnx");

/// The sample rate the bundled weights read.
pub const SAMPLE_RATE: u32 = 16_000;

/// The window the model reads, in samples.
pub const WINDOW: usize = 512;

/// The tail of the previous window the model carries into the next one.
const CONTEXT: usize = 64;

/// The width of one recurrent state row; the model keeps two rows.
const STATE_ROW: usize = 128;

/// The one environment the runtime allows a process, made on first use; a
/// failed start is kept, because the runtime cannot be started twice.
static ENVIRONMENT: OnceLock<AppResult<Environment>> = OnceLock::new();

/// The runtime environment, built once per process.
///
/// # Errors
///
/// Returns an error when the ONNX runtime cannot start.
fn environment() -> AppResult<&'static Environment> {
    ENVIRONMENT
        .get_or_init(|| {
            ort::init()
                .with_name("xenon")
                .with_telemetry(false)
                .build()
                .map_err(|error| AppError::Generic {
                    message: format!("The voice detector failed to start: {error}")
                })
        })
        .as_ref()
        .map_err(|error| AppError::Generic {
            message: error.to_string()
        })
}

/// The step of the setup that failed, with the runtime's reason.
fn failed(step: &str, error: impl std::fmt::Display) -> AppError {
    AppError::Generic {
        message: format!("The voice detector failed to {step}: {error}")
    }
}

/// The model, carrying the state of one recording.
pub struct Silero {
    session: Session,
    state:   Vec<f32>,
    context: Vec<f32>
}

impl Silero {
    /// The model with an empty recording state.
    ///
    /// # Errors
    ///
    /// Returns an error when the runtime cannot start or the weights cannot
    /// be read.
    pub fn new() -> AppResult<Self> {
        let session = Session::builder(environment()?)
            .map_err(|error| failed("open a session", error))?
            .with_intra_threads(1)
            .map_err(|error| failed("set the threads", error))?
            .with_inter_threads(1)
            .map_err(|error| failed("set the threads", error))?
            .with_execution_providers([ep::CPU::default().build()])
            .map_err(|error| failed("select the CPU", error))?
            .commit_from_memory(MODEL)
            .map_err(|error| failed("read the weights", error))?;
        Ok(Self {
            session,
            state: vec![0.0; 2 * STATE_ROW],
            context: vec![0.0; CONTEXT]
        })
    }

    /// The probability that `window` carries a voice, from `0.0` to `1.0`.
    ///
    /// # Errors
    ///
    /// Returns an error when the window is not [`WINDOW`] samples of
    /// [`SAMPLE_RATE`] audio, or the model refuses the run.
    pub fn speech_probability(&mut self, window: &[f32], sample_rate: u32) -> AppResult<f32> {
        if sample_rate != SAMPLE_RATE {
            return Err(AppError::Generic {
                message: format!(
                    "The voice detector reads {SAMPLE_RATE} Hz, not {sample_rate} Hz"
                )
            });
        }
        if window.len() != WINDOW {
            return Err(AppError::Generic {
                message: format!(
                    "The voice detector reads {WINDOW} samples, not {}",
                    window.len()
                )
            });
        }

        let mut input = Vec::with_capacity(CONTEXT + WINDOW);
        input.extend_from_slice(&self.context);
        input.extend_from_slice(window);

        let tensors = inputs![
            Tensor::from_array(([1_usize, CONTEXT + WINDOW], input))
                .map_err(|error| failed("read the window", error))?,
            Tensor::from_array(([2_usize, 1, STATE_ROW], self.state.clone()))
                .map_err(|error| failed("read the state", error))?,
            Tensor::from_array(([1_usize], vec![i64::from(sample_rate)]))
                .map_err(|error| failed("read the rate", error))?
        ];
        let outputs = self
            .session
            .run(tensors)
            .map_err(|error| failed("run a window", error))?;

        let state_key = if outputs.contains_key("stateN") {
            "stateN"
        } else {
            "state"
        };
        let (_, state) = outputs[state_key]
            .try_extract_tensor::<f32>()
            .map_err(|error| failed("read the state back", error))?;
        self.state = state.to_vec();

        let (_, probabilities) = outputs["output"]
            .try_extract_tensor::<f32>()
            .map_err(|error| failed("read the verdict", error))?;
        let probability = *probabilities
            .first()
            .ok_or_else(|| failed("read the verdict", "the model answered nothing"))?;

        self.context.copy_from_slice(&window[WINDOW - CONTEXT..]);
        Ok(probability)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_window_is_not_a_voice() {
        let mut silero = Silero::new().expect("the model loads");
        let quiet = vec![0.0; WINDOW];
        let probability = silero
            .speech_probability(&quiet, SAMPLE_RATE)
            .expect("a quiet window runs");
        assert!(probability < 0.5, "silence read as a voice: {probability}");
    }

    #[test]
    fn the_state_hands_from_one_window_to_the_next() {
        let mut silero = Silero::new().expect("the model loads");
        let quiet = vec![0.0; WINDOW];
        for _ in 0..4 {
            silero
                .speech_probability(&quiet, SAMPLE_RATE)
                .expect("a quiet window runs");
        }
        assert_eq!(silero.state.len(), 2 * STATE_ROW);
        assert_eq!(silero.context.len(), CONTEXT);
    }

    #[test]
    fn a_loud_window_moves_the_state_and_stays_in_range() {
        let mut silero = Silero::new().expect("the model loads");
        silero
            .speech_probability(&vec![0.0; WINDOW], SAMPLE_RATE)
            .expect("a quiet window runs");
        let loud: Vec<f32> = (0..WINDOW)
            .map(|index| if index % 2 == 0 { 0.4 } else { -0.4 })
            .collect();
        let probability = silero
            .speech_probability(&loud, SAMPLE_RATE)
            .expect("a loud window runs");
        assert!(
            (0.0..=1.0).contains(&probability),
            "the verdict left the range: {probability}"
        );
        assert!(
            silero.state.iter().any(|value| *value != 0.0),
            "the model carried no state after a loud window"
        );
        assert!(
            silero.context.iter().any(|value| *value != 0.0),
            "the context carried no audio from the window"
        );
    }

    #[test]
    fn a_window_of_the_wrong_shape_is_refused() {
        let mut silero = Silero::new().expect("the model loads");
        assert!(silero.speech_probability(&[0.0; 100], SAMPLE_RATE).is_err());
        assert!(silero.speech_probability(&[0.0; WINDOW], 8_000).is_err());
    }
}
