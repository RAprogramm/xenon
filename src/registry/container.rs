// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Container specifications and arguments for podman.

mod args;
mod mountpoints;
mod secrets;
mod spec;

pub use args::{GpuArgs, PublishArgs};
pub use mountpoints::{MountpointRequirement, plan_mountpoints, prepare_mountpoints};
pub use secrets::{API_KEY_MODE, API_KEY_SECRET, API_KEY_TARGET, SecretMount, api_key_delivery};
pub use spec::{ContainerSpec, NpuMount, VolumeSpec, parse_extra_env};
