// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The machine-readable status report and the warnings it carries.

use super::{
    output::{SearchStatus, StatusOutput},
    text::update_checked_minutes
};
use crate::{
    registry::upstream::EngineUpdate,
    system::{
        check::{MachineCheck, Requirement, State},
        machine::MachineInfo
    }
};

impl MachineReport {
    /// Build the machine section from the facts and the check.
    fn new(info: &MachineInfo, check: &MachineCheck) -> Self {
        Self {
            cpu_model:              info.cpu.model.clone(),
            cpu_threads:            info.cpu.threads,
            memory_total_bytes:     info.memory.total,
            memory_available_bytes: info.memory.available,
            gpu_name:               info.gpu.as_ref().map(|gpu| gpu.name.clone()),
            gpu_driver:             info.gpu.as_ref().map(|gpu| gpu.driver.clone()),
            gpu_vram_total_bytes:   info.gpu.as_ref().map(|gpu| gpu.vram_total),
            gpu_gtt_total_bytes:    info.gpu.as_ref().map(|gpu| gpu.gtt_total),
            npu_device:             info.npu.as_ref().map(|npu| npu.device.clone()),
            npu_driver:             info.npu.as_ref().map(|npu| npu.driver.clone()),
            disk_free_bytes:        info.disk.as_ref().map(|disk| disk.free),
            disk_total_bytes:       info.disk.as_ref().map(|disk| disk.total),
            kernel_release:         info.kernel.release.clone(),
            runtime:                info.runtime.as_ref().map(|runtime| runtime.name.clone()),
            requirements:           check
                .requirements
                .iter()
                .map(RequirementReport::new)
                .collect()
        }
    }
}

impl RequirementReport {
    /// Build one requirement row from the checked requirement.
    fn new(requirement: &Requirement) -> Self {
        let state = match requirement.state {
            State::Met => "met",
            State::Missing => "missing",
            State::Warning => "warning"
        };
        Self {
            name: requirement.name,
            state,
            fix: requirement.fix.clone()
        }
    }
}

impl StatusOutput {
    /// The server section of the report.
    fn to_server_report(&self) -> ServerReport {
        ServerReport {
            running:                self.is_running(),
            container_status:       (!self.container_status.is_empty())
                .then(|| self.container_status.clone()),
            version:                self.version.clone(),
            port:                   self.port,
            last_used_model:        self.last_used.map(|key| key.to_string()),
            context_tokens:         self.context,
            vision:                 self.vision,
            slots:                  self.slots,
            in_flight:              self.in_flight,
            queued:                 self.queued,
            decode_tok_s:           self.metrics.decode_tok_s,
            prompt_tok_s:           self.metrics.prompt_tok_s,
            prompt_tokens_total:    self.metrics.prompt_tokens_total,
            generated_tokens_total: self.metrics.generated_tokens_total,
            requests_total:         self.metrics.requests_total,
            busy_for_seconds:       self.metrics.busy_for_s,
            drafter:                self.drafter.clone(),
            draft_tokens_total:     self.metrics.draft_tokens_total,
            draft_accepted_total:   self.metrics.draft_accepted_total,
            compact_total:          self.metrics.compact_total,
            kv_cache_type:          self.kv_cache_type.clone(),
            kv_pool_positions:      self.kv_pool_positions,
            kv_used_positions:      self.metrics.kv_used_positions,
            update:                 UpdateReport {
                up_to_date:          !matches!(self.update_hint, Some(EngineUpdate::Available(_))),
                hint:                self
                    .update_hint
                    .as_ref()
                    .and_then(EngineUpdate::text)
                    .map(str::to_string),
                checked_minutes_ago: update_checked_minutes()
            },
            search:                 match self.search_status {
                SearchStatus::Running => "running",
                SearchStatus::Unreachable => "unreachable",
                SearchStatus::Stopped => "stopped",
                SearchStatus::NotSetup => "not_setup"
            }
        }
    }

    /// The KV cache fill level in percent, when both numbers are known.
    #[must_use]
    pub fn kv_percent(&self) -> Option<u64> {
        let used = self.metrics.kv_used_positions?;
        let pool = self.kv_pool_positions?;
        Some(used.saturating_mul(100).checked_div(pool).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::{StatusOutput, collect_warnings};
    use crate::{registry::models::ModelKey, system::check::MachineCheck};

    #[test]
    fn a_server_that_runs_another_model_warns() {
        let mut status = StatusOutput::idle(8731);
        status.model = Some(ModelKey::Qwen);
        status.last_used = Some(ModelKey::Qwen4_35B);
        let warnings = collect_warnings(
            &status,
            &MachineCheck {
                requirements: vec![]
            },
            None
        );
        let mismatch = warnings
            .iter()
            .find(|warning| warning.code == crate::cli::report::WarningCode::ModelMismatch)
            .expect("the mismatch warning");
        assert!(mismatch.message.contains("qwen4-35b"));
        assert_eq!(mismatch.hint.as_deref(), Some("xenon model use qwen4-35b"));
    }

    #[test]
    fn a_server_that_runs_the_selected_model_stays_quiet() {
        let mut status = StatusOutput::idle(8731);
        status.model = Some(ModelKey::Qwen4_35B);
        status.last_used = Some(ModelKey::Qwen4_35B);
        let warnings = collect_warnings(
            &status,
            &MachineCheck {
                requirements: vec![]
            },
            None
        );
        assert!(
            !warnings
                .iter()
                .any(|warning| warning.code == crate::cli::report::WarningCode::ModelMismatch)
        );
    }
}

mod build;
mod sections;

pub use build::{build_status_report, collect_warnings, config_exists};
use sections::{MachineReport, RequirementReport, ServerReport, UpdateReport};
