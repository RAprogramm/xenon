// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! What the user reaches on the graphics devices: the device nodes, and the
//! requirement built from them.

use super::model::{Requirement, State};

/// What the user reaches on the graphics devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceAccess {
    /// `/dev/kfd` opens for reading and writing.
    pub kfd:    bool,
    /// A `/dev/dri/render*` node opens for reading and writing.
    pub render: bool
}

impl DeviceAccess {
    /// Whether the user reaches both devices.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.kfd && self.render
    }
}

/// Whether one device node opens for reading and writing.
fn node_writable(path: &std::path::Path) -> bool {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .is_ok()
}

/// What the user reaches on the graphics devices.
///
/// The answer comes from opening the nodes, not from group names: the
/// groups differ between distributions, and the open either works or it
/// does not.
#[must_use]
pub fn device_access() -> DeviceAccess {
    let kfd = node_writable(std::path::Path::new("/dev/kfd"));
    let render = std::path::Path::new("/dev/dri")
        .read_dir()
        .is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry.file_name().to_string_lossy().starts_with("render")
                    && node_writable(&entry.path())
            })
        });

    DeviceAccess {
        kfd,
        render
    }
}

/// The access to the graphics devices.
pub fn access_requirement() -> Requirement {
    let access = device_access();

    if access.complete() {
        return Requirement {
            name:  "Device access",
            found: "/dev/kfd · /dev/dri/render*".to_string(),
            state: State::Met,
            fix:   None
        };
    }

    Requirement {
        name: "Device access",
        found: if access.kfd {
            "/dev/kfd · no render node".to_string()
        } else {
            "no /dev/kfd".to_string()
        },
        state: State::Missing,
        fix: Some(
            "add your user to the render and video groups: sudo usermod -aG render,video $USER — then log out and back in"
                .to_string(),
        ),
    }
}
