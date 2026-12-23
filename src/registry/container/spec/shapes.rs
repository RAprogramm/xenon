// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The data shapes of a container specification.

use std::path::PathBuf;

use super::super::{
    args::{GpuArgs, PublishArgs},
    secrets::SecretMount
};

pub struct NpuMount {
    /// The NPU model ids the server serves.
    pub ids:    String,
    /// The NPU device the container uses.
    pub device: String,
    /// The folder that holds the NPU weights.
    pub dir:    PathBuf
}

/// Container specification for a model.
#[derive(Debug, Clone)]
pub struct ContainerSpec {
    pub name:         String,
    pub image:        String,
    pub gpu_args:     GpuArgs,
    pub publish_args: PublishArgs,
    pub env:          Vec<(String, String)>,
    pub volumes:      Vec<VolumeSpec>,
    pub devices:      Vec<String>,
    pub secrets:      Vec<SecretMount>,
    pub extra_args:   Vec<String>,
    pub rm:           bool,
    pub detach:       bool,
    pub log_driver:   Option<String>,
    pub log_path:     Option<PathBuf>
}

/// One host path bound into the container.
#[derive(Debug, Clone)]
pub struct VolumeSpec {
    /// The path on the host.
    pub source:   PathBuf,
    /// The path the mount takes inside the container.
    pub target:   String,
    /// Whether the container may write through the mount.
    pub readonly: bool
}
