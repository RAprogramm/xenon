// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Container specifications and arguments for podman.

mod args;
mod spec;

pub use args::{GpuArgs, PublishArgs};
pub use spec::{ContainerSpec, NpuMount, VolumeSpec};
