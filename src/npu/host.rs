// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! NPU host gates — IOMMU and fabric clock check/install.

mod check;
mod firmware;
mod install;

pub use check::{IommuState, host_check};
pub use firmware::FirmwareState;
pub use install::{InstallNote, host_install};
