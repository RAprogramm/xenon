// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Reading the machine and checking it against what the engine needs.

use std::path::Path;

use crate::system::{
    check::{MachineCheck, check, device_access},
    machine::{MachineInfo, detect}
};

/// The machine as it stands, checked against what the engine needs.
///
/// # Arguments
///
/// * `models_dir` — where the weights live, when the configuration names one.
///
/// # Returns
///
/// The machine facts and the check result, ready for any of the reports.
#[must_use]
pub fn detect_and_check(models_dir: Option<&Path>) -> (MachineInfo, MachineCheck) {
    let info = detect(models_dir);
    let check = check(&info, device_access());
    (info, check)
}
