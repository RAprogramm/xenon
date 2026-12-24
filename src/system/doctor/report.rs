// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The report the doctor writes: the level a check earns and the kernel
//! node it reads the floor from.

use std::{
    fs::{read_dir, read_to_string},
    path::PathBuf
};

use super::host::GFX_TARGET;

/// How a check turned out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// The host is as the start expects it.
    Ok,
    /// The start works, with a caveat worth reading.
    Warn,
    /// The start refuses or degrades until this is fixed.
    Fail
}

/// The KFD node of the Strix Halo GPU, when the topology exposes it.
pub struct KfdNode {
    pub capability: u64,
    pub cwsr_size:  Option<u64>,
    pub ctl_stack:  Option<u64>,
    pub simd_count: Option<u64>
}

/// The topology node whose `gfx_target_version` names Strix Halo.
pub fn strix_node() -> Option<KfdNode> {
    let root = PathBuf::from("/sys/class/kfd/kfd/topology/nodes");
    for entry in read_dir(root).ok()?.flatten() {
        let properties = read_to_string(entry.path().join("properties")).ok()?;
        let value = |key: &str| {
            properties.lines().find_map(|line| {
                let (name, value) = line.split_once(' ')?;
                (name == key).then(|| value.trim().parse::<u64>().ok())?
            })
        };
        if value("gfx_target_version")? == GFX_TARGET {
            return Some(KfdNode {
                capability: value("capability").unwrap_or(0),
                cwsr_size:  value("cwsr_size"),
                ctl_stack:  value("ctl_stack_size"),
                simd_count: value("simd_count")
            });
        }
    }
    None
}
