// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The shapes the machine readings take.

/// The processor of the machine.
#[derive(Debug, Clone)]
pub struct CpuInfo {
    /// The marketing name the kernel reports.
    pub model:   String,
    /// The number of logical processors.
    pub threads: usize
}

/// The memory of the machine.
#[derive(Debug, Clone)]
pub struct MemoryInfo {
    /// The installed memory in bytes.
    pub total:     u64,
    /// The memory the kernel can hand out right now, in bytes.
    pub available: u64,
    /// The swap space in bytes.
    pub swap:      u64
}

/// The graphics processor of the machine.
#[derive(Debug, Clone)]
pub struct GpuInfo {
    /// The name of the card.
    pub name:       String,
    /// The video memory in bytes.
    pub vram_total: u64,
    /// The video memory in use, in bytes.
    pub vram_used:  u64,
    /// The graphics translation table in bytes: the memory the engine maps
    /// the model into, which on Strix Halo is the memory of the machine.
    pub gtt_total:  u64,
    /// The driver the card runs on.
    pub driver:     String
}

/// The accelerator of the machine.
#[derive(Debug, Clone)]
pub struct NpuInfo {
    /// The device node of the accelerator.
    pub device: String,
    /// The driver the accelerator runs on.
    pub driver: String
}

/// The disk the weights live on.
#[derive(Debug, Clone)]
pub struct DiskInfo {
    /// The path the reading is about.
    pub path:  String,
    /// The free space in bytes.
    pub free:  u64,
    /// The whole space in bytes.
    pub total: u64
}

/// The kernel of the machine.
#[derive(Debug, Clone)]
pub struct KernelInfo {
    /// The release of the running kernel.
    pub release:    String,
    /// The parameters that decide how the accelerator is reached.
    pub parameters: Vec<String>
}

/// The container runtime of the machine.
#[derive(Debug, Clone)]
pub struct RuntimeInfo {
    /// The name and the version of the runtime.
    pub name: String
}

/// Everything the engine needs from the machine.
#[derive(Debug, Clone)]
pub struct MachineInfo {
    /// The processor.
    pub cpu:     CpuInfo,
    /// The memory.
    pub memory:  MemoryInfo,
    /// The graphics processor, when the machine has one.
    pub gpu:     Option<GpuInfo>,
    /// The accelerator, when the machine has one.
    pub npu:     Option<NpuInfo>,
    /// The disk the weights live on.
    pub disk:    Option<DiskInfo>,
    /// The kernel.
    pub kernel:  KernelInfo,
    /// The container runtime, when the machine has one.
    pub runtime: Option<RuntimeInfo>
}
