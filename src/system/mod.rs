// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! What this machine is, and whether it can run the engine.
//!
//! The wrapper exists for one machine class, so it reads the machine first and
//! tells what it found and what is still missing before anything starts.

pub mod bootloader;
pub mod check;
pub mod machine;
pub mod report;
pub mod systemd;

pub use check::{MachineCheck, Requirement, State};
pub use machine::MachineInfo;
