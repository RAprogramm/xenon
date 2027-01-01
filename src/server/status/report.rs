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
            running:                 self.is_running(),
            container_status:        (!self.container_status.is_empty())
                .then(|| self.container_status.clone()),
            version:                 self
                .version
                .clone()
                .filter(|_| self.version_names_the_engine()),
            loom_kind:               self.loom_kind.map(|kind| kind.as_str()),
            loom_refusals:           self.loom_refusals.as_ref().map(|fields| {
                fields
                    .iter()
                    .map(crate::weights::RefusedField::as_str)
                    .collect()
            }),
            port:                    self.port,
            last_used_model:         self.last_used.map(|key| key.to_string()),
            context_tokens:          self.context,
            vision:                  self.vision,
            slots:                   self.slots,
            in_flight:               self.in_flight,
            queued:                  self.queued,
            decode_tok_s:            self.metrics.decode_tok_s,
            prompt_tok_s:            self.metrics.prompt_tok_s,
            prompt_tokens_total:     self.metrics.prompt_tokens_total,
            generated_tokens_total:  self.metrics.generated_tokens_total,
            requests_total:          self.metrics.requests_total,
            busy_for_seconds:        self.metrics.busy_for_s,
            drafter:                 self.drafter.clone(),
            draft_tokens_total:      self.metrics.draft_tokens_total,
            draft_accepted_total:    self.metrics.draft_accepted_total,
            compact_total:           self.metrics.compact_total,
            kv_cache_type:           self.kv_cache_type.clone(),
            kv_pool_positions:       self.kv_pool_positions,
            kv_used_positions:       self.metrics.kv_used_positions,
            cache_disk_enabled:      self.metrics.cache_disk_enabled,
            cache_disk_bytes:        self.metrics.cache_disk_bytes,
            cache_disk_budget_bytes: self.metrics.cache_disk_budget_bytes,
            cache_disk_hits_total:   self.metrics.cache_disk_hits_total,
            update:                  UpdateReport {
                up_to_date:          !matches!(self.update_hint, Some(EngineUpdate::Available(_))),
                hint:                self
                    .update_hint
                    .as_ref()
                    .and_then(EngineUpdate::text)
                    .map(str::to_string),
                checked_minutes_ago: update_checked_minutes()
            },
            search:                  match self.search_status {
                SearchStatus::Running => "running",
                SearchStatus::Unreachable => "unreachable",
                SearchStatus::Stopped => "stopped",
                SearchStatus::NotSetup => "not_setup"
            },
            params:                  self.param_drift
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
    use crate::{
        registry::models::ModelKey, server::status::output::compare_param,
        system::check::MachineCheck, weights::PackageKind
    };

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

    #[test]
    fn a_live_server_with_stale_podman_state_warns_about_drift() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "running (podman state out of sync)".to_string();
        status.container_state_drift = true;
        let warnings = collect_warnings(
            &status,
            &MachineCheck {
                requirements: vec![]
            },
            None
        );
        let drift = warnings
            .iter()
            .find(|warning| warning.code == crate::cli::report::WarningCode::ContainerStateDrift)
            .expect("the drift warning");
        assert!(drift.message.contains("Podman"));
    }

    #[test]
    fn a_consistent_container_reports_no_drift() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        let warnings = collect_warnings(
            &status,
            &MachineCheck {
                requirements: vec![]
            },
            None
        );
        assert!(
            !warnings.iter().any(
                |warning| warning.code == crate::cli::report::WarningCode::ContainerStateDrift
            )
        );
    }

    #[test]
    fn a_loom_report_names_no_engine_version() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        status.version = Some("0.25.0".to_string());
        status.kv_cache_type = Some("loom".to_string());
        status.kv_pool_positions = Some(262_144);
        let report = status.to_server_report();
        assert!(
            report.version.is_none(),
            "the image version is not the engine's"
        );
        assert_eq!(report.kv_cache_type.as_deref(), Some("loom"));
        assert_eq!(report.kv_pool_positions, Some(262_144));
    }

    #[test]
    fn a_report_carries_the_disk_cache_tier_the_metrics_answer() {
        let mut status = StatusOutput::idle(8731);
        status.metrics.cache_disk_enabled = Some(true);
        status.metrics.cache_disk_bytes = Some(1024);
        status.metrics.cache_disk_budget_bytes = Some(0);
        status.metrics.cache_disk_hits_total = Some(3);
        let report = status.to_server_report();
        assert_eq!(report.cache_disk_enabled, Some(true));
        assert_eq!(report.cache_disk_bytes, Some(1024));
        assert_eq!(report.cache_disk_budget_bytes, Some(0));
        assert_eq!(report.cache_disk_hits_total, Some(3));
    }

    #[test]
    fn a_report_without_the_disk_counters_names_no_tier() {
        let report = StatusOutput::idle(8731).to_server_report();
        assert_eq!(report.cache_disk_enabled, None);
        assert_eq!(report.cache_disk_bytes, None);
        assert_eq!(report.cache_disk_budget_bytes, None);
        assert_eq!(report.cache_disk_hits_total, None);
    }

    #[test]
    fn a_false_version_match_names_no_engine_version() {
        let mut status = StatusOutput::idle(8731);
        status.version = Some("0.25.0".to_string());
        status.version_match = Some(false);
        assert!(status.to_server_report().version.is_none());
    }

    #[test]
    fn a_checkpoint_report_keeps_the_engine_version() {
        let mut status = StatusOutput::idle(8731);
        status.version = Some("0.25.0".to_string());
        status.kv_cache_type = Some("bf16".to_string());
        status.version_match = Some(true);
        let report = status.to_server_report();
        assert_eq!(report.version.as_deref(), Some("0.25.0"));
    }

    #[test]
    fn a_report_carries_the_kind_of_the_package_the_checkpoint_names() {
        let mut status = StatusOutput::idle(8731);
        status.loom_kind = Some(PackageKind::Speech);
        let report = status.to_server_report();
        assert_eq!(report.loom_kind, Some("speech"));
    }

    #[test]
    fn a_report_without_a_package_names_no_kind() {
        let status = StatusOutput::idle(8731);
        assert_eq!(status.to_server_report().loom_kind, None);
        assert!(status.to_server_report().loom_refusals.is_none());
    }

    #[test]
    fn a_report_carries_the_refusals_of_the_package_the_checkpoint_names() {
        let mut status = StatusOutput::idle(8731);
        status.loom_refusals = Some(vec![
            crate::weights::RefusedField::Tools,
            crate::weights::RefusedField::Logprobs,
        ]);
        let report = status.to_server_report();
        assert_eq!(
            report.loom_refusals,
            Some(vec!["tools", "logprobs, top_logprobs"])
        );
    }

    #[test]
    fn a_parameter_that_differs_names_the_drift() {
        let drift = compare_param(Some(262_144), Some(131_072));
        assert!(drift.drift);
        assert_eq!(drift.running, Some(262_144));
        assert_eq!(drift.next_start, Some(131_072));
    }

    #[test]
    fn a_parameter_that_matches_names_no_drift() {
        let drift = compare_param(Some(262_144), Some(262_144));
        assert!(!drift.drift);
    }

    #[test]
    fn an_unset_setting_claims_no_drift() {
        let drift = compare_param(Some(262_144), None);
        assert!(
            !drift.drift,
            "the engine picks the default; nothing to compare"
        );
        assert_eq!(drift.next_start, None);
    }

    #[test]
    fn the_report_carries_the_engine_parameters_running_against_next_start() {
        let mut status = StatusOutput::idle(8731);
        status.param_drift.context = compare_param(Some(262_144), Some(131_072));
        status.param_drift.slots = compare_param(Some(8), Some(8));
        let report = status.to_server_report();
        assert!(report.params.context.drift);
        assert_eq!(report.params.context.running, Some(262_144));
        assert_eq!(report.params.context.next_start, Some(131_072));
        assert!(!report.params.slots.drift);
        assert!(
            !report.params.kv_pool_positions.drift,
            "an unset pool names no drift"
        );
    }
}

mod build;
mod sections;

pub use build::{build_status_report, collect_warnings, config_exists};
use sections::{MachineReport, RequirementReport, ServerReport, UpdateReport};
