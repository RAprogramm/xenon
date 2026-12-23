// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! NPU device and model shapes.

use std::{env::var, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::weights::gibibytes_f64;

/// NPU device path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpuDevice {
    pub path: PathBuf
}

impl NpuDevice {
    /// The device the machine has, when it has one.
    #[must_use]
    pub fn detect() -> Option<Self> {
        let path = PathBuf::from("/dev/accel/accel0");
        if path.exists() {
            Some(Self {
                path
            })
        } else {
            None
        }
    }

    /// The device the environment names, when it names one that exists.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        var("HALOGEN_NPU_DEVICE")
            .ok()
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .map(|path| Self {
                path
            })
    }

    /// The device the environment names, or the one the machine has.
    #[must_use]
    pub fn resolve() -> Option<Self> {
        Self::from_env().or_else(Self::detect)
    }
}

/// NPU model entry from the image manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpuModel {
    pub id:       String,
    pub repo:     String,
    pub revision: String,
    pub task:     String,
    pub devices:  String,
    pub files:    Vec<NpuModelFile>
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpuModelFile {
    pub path:   String,
    pub size:   u64,
    pub sha256: String
}

impl NpuModel {
    #[must_use]
    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    #[must_use]
    pub fn total_size_gib(&self) -> f64 {
        gibibytes_f64(self.total_size())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCheckResult {
    pub id:       String,
    pub state:    String,
    pub good:     usize,
    pub total:    usize,
    pub size_gib: f64,
    pub missing:  usize,
    pub wrong:    usize
}

#[derive(Debug, Clone)]
pub struct FetchTask {
    pub model_id: String,
    pub repo:     String,
    pub revision: String,
    pub path:     String,
    pub size:     u64,
    pub sha256:   String,
    pub dest:     PathBuf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_npu_device_detect() {
        if let Some(device) = NpuDevice::detect() {
            assert!(device.path.exists());
        }
    }
}
