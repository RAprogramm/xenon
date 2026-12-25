// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The machine documents: the `system` report and the doctor's checks.
//!
//! The machine keys mirror the ones the server status report carries, so one
//! consumer reads both documents with one set of names.

use serde_json::{Value, json};

use super::list_document;
use crate::system::{
    check::{MachineCheck, Requirement, State},
    doctor::{Check, Level},
    machine::MachineInfo
};

/// The document the `system` command prints with `--json`.
///
/// The bytes stay raw: the document carries the numbers, not the words the
/// table rounds them into.
#[must_use]
pub fn system_document(info: &MachineInfo, check: &MachineCheck) -> Value {
    json!({
        "ready": check.ready(),
        "cpu_model": info.cpu.model,
        "cpu_threads": info.cpu.threads,
        "memory_total_bytes": info.memory.total,
        "memory_available_bytes": info.memory.available,
        "memory_swap_bytes": info.memory.swap,
        "gpu_name": info.gpu.as_ref().map(|gpu| gpu.name.clone()),
        "gpu_driver": info.gpu.as_ref().map(|gpu| gpu.driver.clone()),
        "gpu_vram_total_bytes": info.gpu.as_ref().map(|gpu| gpu.vram_total),
        "gpu_vram_used_bytes": info.gpu.as_ref().map(|gpu| gpu.vram_used),
        "gpu_gtt_total_bytes": info.gpu.as_ref().map(|gpu| gpu.gtt_total),
        "npu_device": info.npu.as_ref().map(|npu| npu.device.clone()),
        "npu_driver": info.npu.as_ref().map(|npu| npu.driver.clone()),
        "disk_path": info.disk.as_ref().map(|disk| disk.path.clone()),
        "disk_free_bytes": info.disk.as_ref().map(|disk| disk.free),
        "disk_total_bytes": info.disk.as_ref().map(|disk| disk.total),
        "kernel_release": info.kernel.release,
        "runtime": info.runtime.as_ref().map(|runtime| runtime.name.clone()),
        "requirements": check
            .requirements
            .iter()
            .map(requirement_item)
            .collect::<Vec<_>>()
    })
}

/// The document the `doctor` command prints with `--json`.
#[must_use]
pub fn doctor_document(checks: &[Check]) -> Value {
    let items: Vec<Value> = checks.iter().map(doctor_item).collect();
    let total = items.len();
    list_document(&items, total)
}

/// One requirement as the machine document carries it.
fn requirement_item(requirement: &Requirement) -> Value {
    json!({
        "name": requirement.name,
        "found": requirement.found,
        "state": state_text(requirement.state),
        "fix": requirement.fix
    })
}

/// One check as the doctor document carries it.
fn doctor_item(check: &Check) -> Value {
    json!({
        "name": check.name,
        "level": level_text(check.level),
        "detail": check.detail
    })
}

/// The state of a requirement, in the words the documents use.
const fn state_text(state: State) -> &'static str {
    match state {
        State::Met => "met",
        State::Warning => "warning",
        State::Missing => "missing"
    }
}

/// The level of a check, in the words the document uses.
const fn level_text(level: Level) -> &'static str {
    match level {
        Level::Ok => "ok",
        Level::Warn => "warning",
        Level::Fail => "failed"
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{doctor_document, state_text};
    use crate::system::{
        check::State,
        doctor::{Check, Level}
    };

    #[test]
    fn the_requirement_states_are_the_document_words() {
        assert_eq!(state_text(State::Met), "met");
        assert_eq!(state_text(State::Warning), "warning");
        assert_eq!(state_text(State::Missing), "missing");
    }

    #[test]
    fn the_doctor_document_carries_items_and_the_total() {
        let checks = vec![
            Check {
                name:   "Kernel".to_string(),
                level:  Level::Ok,
                detail: "6.18.4".to_string()
            },
            Check {
                name:   "GTT".to_string(),
                level:  Level::Fail,
                detail: "the carve-out is off".to_string()
            },
        ];
        let document = doctor_document(&checks);
        assert_eq!(document["total"], json!(2));
        assert_eq!(document["items"][0]["level"], json!("ok"));
        assert_eq!(document["items"][1]["level"], json!("failed"));
    }
}
