// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The voice I/O of Xenon: capture, echo cancellation, VAD, and playback.
//!
//! The crate owns the audio stack and nothing else. It never talks to the
//! server and never reads the settings: the caller picks the devices, feeds
//! the preferences, and consumes the recordings. A session lives beside this
//! crate, in the binary that installs a warning hook at startup.
//!
//! # Examples
//!
//! ```
//! use xenon_voice::audio;
//!
//! let (devices, speakers) = audio::list_devices();
//! assert!(speakers.len() >= 1 || devices.is_empty());
//! ```

use std::sync::OnceLock;

pub mod audio;
pub mod duplex;
pub mod vad;

/// The microphone the host gives, held by name.
#[derive(Clone, Debug)]
pub struct InputDevice {
    device: cpal::Device,
    name:   String
}

impl InputDevice {
    /// The raw device the capture opens.
    pub(crate) const fn cpal(&self) -> &cpal::Device {
        &self.device
    }

    /// The device the host named, chosen by the preference.
    ///
    /// # Arguments
    ///
    /// * `preference` — the configured device name, empty for the default.
    ///
    /// # Errors
    ///
    /// Returns an error when no input device answers.
    pub fn input_for(preference: &str) -> AppResult<Self> {
        audio::input_device_for(preference)
    }

    /// The name the host gave the device.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

type Warn = fn(&str);

static WARN: OnceLock<Warn> = OnceLock::new();

/// Install the printer the crate reports its notes through.
///
/// The audio path has no terminal styling of its own, so the binary hands a
/// printer in at startup and every note goes through it. The printer owns the
/// terminal alone: the crate records every note through `tracing` itself, so
/// the printer must not record a second event for the same note.
///
/// # Arguments
///
/// * `printer` — the function the notes go to.
///
/// # Examples
///
/// ```
/// xenon_voice::install_warn(|message| eprintln!("note: {message}"));
/// ```
pub fn install_warn(printer: fn(&str)) {
    let _ = WARN.set(printer);
}

/// The note the audio path reports.
///
/// The note travels twice: `tracing` carries it to the journal, and the
/// printer the binary installed puts it on the terminal.
pub(crate) fn warn(message: &str) {
    tracing::warn!("{message}");
    if let Some(printer) = WARN.get() {
        printer(message);
    }
}

/// The error the voice I/O returns.
#[derive(Debug, masterror::Error)]
pub enum AppError {
    /// The audio path refused something.
    #[error("{message}")]
    Generic {
        /// What refused and why.
        message: String
    },

    /// The caller sent a refusal of its own through a channel.
    #[error("{message}")]
    Forwarded {
        /// The refusal the caller produced.
        message: String
    }
}

/// The result the crate returns.
pub type AppResult<T> = Result<T, AppError>;
