// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! What this machine is made of, and what the engine needs from it.
//!
//! The data comes from the kernel: the processor and the memory from
//! `/proc`, the graphics and the accelerator from `/sys`, the disk from
//! `df`. Every reading may be missing, and a missing reading is reported as
//! unknown rather than guessed.

mod cards;
mod cpu;
mod host;
mod info;
mod memory;

pub use cards::{card_dirs, gpu, npu};
pub use cpu::cpu;
pub use host::{detect, disk, kernel, runtime};
pub use info::{
    CpuInfo, DiskInfo, GpuInfo, KernelInfo, MachineInfo, MemoryInfo, NpuInfo, RuntimeInfo
};
pub use memory::memory;
