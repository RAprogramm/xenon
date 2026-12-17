// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU host gates — IOMMU and fabric clock check/install.

mod check;
mod firmware;
mod install;

pub use check::host_check;
pub use install::host_install;
pub(crate) use install::patch_sdboot_manage;
