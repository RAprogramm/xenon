// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The machine-readable status report and the warnings it carries.

use serde::Serialize;

use super::{
    output::{SearchStatus, StatusOutput, server_status},
    query::container_memory,
    text::update_checked_minutes
};
use crate::{
    cli::report::{SCHEMA_VERSION, Warning, WarningCode},
    config::Config,
    error::AppResult,
    system::{
        check::{MachineCheck, Requirement, State},
        machine::MachineInfo
    }
};

#[must_use]
pub fn collect_warnings(status: &StatusOutput, check: &MachineCheck) -> Vec<Warning> {
    let mut warnings = Vec::new();

    if let Some(reason) = crate::dev::install::staleness() {
        warnings.push(Warning::new(
            WarningCode::BinaryOutdated,
            format!("The CLI binary is outdated — {reason}"),
            Some("xenon dev install".to_string())
        ));
    }
    if let Some(hint) = &status.update_hint {
        warnings.push(Warning::new(
            WarningCode::EngineUpdateAvailable,
            hint.clone(),
            Some("xenon upgrade --engine".to_string())
        ));
    }
    if let Some(percent) = status.kv_percent()
        && percent >= 90
    {
        warnings.push(Warning::new(
            WarningCode::KvCacheHigh,
            format!("The KV cache is {percent}% full — restart the model to clear it: `xenon model restart`"),
            Some("xenon model restart".to_string())
        ));
    }
    for requirement in &check.requirements {
        if requirement.state != State::Met {
            warnings.push(Warning::new(
                WarningCode::RequirementUnmet,
                format!("{} — {}", requirement.name, requirement.found),
                requirement.fix.clone()
            ));
        }
    }

    warnings
}

/// Build the JSON status report from the machine and the server.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
pub async fn build_status_report(config: &Config) -> AppResult<StatusReport> {
    let (machine, check) = crate::system::report::detect_and_check(config.models_dir.as_deref());
    let status = server_status(config).await?;
    let warnings = collect_warnings(&status, &check);

    Ok(StatusReport {
        schema_version: SCHEMA_VERSION,
        cli: CliReport {
            version:      env!("CARGO_PKG_VERSION"),
            install_path: crate::dev::install::installed_path().display().to_string(),
            up_to_date:   crate::dev::install::staleness().is_none()
        },
        machine: MachineReport::new(&machine, &check),
        server: status.to_server_report(),
        models: model_reports(&status),
        warnings
    })
}

/// The JSON report of the status: the CLI, the machine, the server, the
/// loaded models, and the warnings.
#[derive(Debug, Serialize)]
pub struct StatusReport {
    /// The version of the JSON contract, for the scripts that read it.
    schema_version: u32,
    /// The CLI itself: its version and its install.
    cli:            CliReport,
    /// The machine and the requirements it meets.
    machine:        MachineReport,
    /// The server, its engine, and its counters.
    server:         ServerReport,
    /// The models loaded and ready.
    models:         Vec<ModelReport>,
    /// The warnings, each with its code and its fix.
    warnings:       Vec<Warning>
}

/// The CLI section of the report.
#[derive(Debug, Serialize)]
struct CliReport {
    /// The version of the CLI binary.
    version:      &'static str,
    /// Where the CLI binary lives.
    install_path: String,
    /// Whether the binary is up to date with the source.
    up_to_date:   bool
}

/// The machine section of the report, in raw bytes and stable keys.
#[derive(Debug, Serialize)]
struct MachineReport {
    /// The processor model.
    cpu_model:              String,
    /// The processor thread count.
    cpu_threads:            usize,
    /// The total memory, in bytes.
    memory_total_bytes:     u64,
    /// The memory free right now, in bytes.
    memory_available_bytes: u64,
    /// The graphics card name, when one was found.
    gpu_name:               Option<String>,
    /// The graphics driver, when one was found.
    gpu_driver:             Option<String>,
    /// The graphics memory, in bytes.
    gpu_vram_total_bytes:   Option<u64>,
    /// The unified graphics memory, in bytes.
    gpu_gtt_total_bytes:    Option<u64>,
    /// The accelerator device, when one was found.
    npu_device:             Option<String>,
    /// The accelerator driver, when one was found.
    npu_driver:             Option<String>,
    /// The free disk space, in bytes.
    disk_free_bytes:        Option<u64>,
    /// The total disk space, in bytes.
    disk_total_bytes:       Option<u64>,
    /// The kernel release.
    kernel_release:         String,
    /// The container runtime, when one was found.
    runtime:                Option<String>,
    /// Every requirement, with the state the machine meets it in.
    requirements:           Vec<RequirementReport>
}

/// One machine requirement in the report.
#[derive(Debug, Serialize)]
struct RequirementReport {
    /// What the requirement is.
    name:  &'static str,
    /// The state: `met`, `warning`, or `missing`.
    state: &'static str,
    /// What to do when the requirement is not met.
    fix:   Option<String>
}

/// The server section of the report.
#[derive(Debug, Serialize)]
struct ServerReport {
    /// Whether the server container runs.
    running:                bool,
    /// The container status text, when it runs.
    container_status:       Option<String>,
    /// The engine version.
    version:                Option<String>,
    /// The port the server answers on.
    port:                   u16,
    /// The last model the server served.
    last_used_model:        Option<String>,
    /// The context the engine started with, in tokens.
    context_tokens:         Option<u64>,
    /// Whether vision is enabled.
    vision:                 Option<bool>,
    /// The chat slots the engine serves.
    slots:                  Option<u32>,
    /// The requests in flight.
    in_flight:              Option<u32>,
    /// The requests queued.
    queued:                 Option<u32>,
    /// The decode speed, in tokens per second.
    decode_tok_s:           Option<f64>,
    /// The prefill speed, in tokens per second.
    prompt_tok_s:           Option<f64>,
    /// The prompt tokens served since the start.
    prompt_tokens_total:    Option<f64>,
    /// The tokens generated since the start.
    generated_tokens_total: Option<f64>,
    /// The requests the engine completed since its start.
    requests_total:         Option<u64>,
    /// How long the oldest request in flight has been running, in seconds.
    busy_for_seconds:       Option<f64>,
    /// The speculative drafter the engine uses, such as `mtp`.
    drafter:                Option<String>,
    /// The draft tokens the drafter proposed since its start.
    draft_tokens_total:     Option<f64>,
    /// The draft tokens the engine accepted since its start.
    draft_accepted_total:   Option<f64>,
    /// The KV pool compaction events since the engine start.
    compact_total:          Option<u64>,
    /// The KV cache dtype.
    kv_cache_type:          Option<String>,
    /// The KV cache pool, in positions.
    kv_pool_positions:      Option<u64>,
    /// The KV cache positions in use.
    kv_used_positions:      Option<u64>,
    /// The engine image against the upstream registry.
    update:                 UpdateReport,
    /// The web search service: `running`, `stopped`, or `not_setup`.
    search:                 &'static str
}

/// The update section of the report.
#[derive(Debug, Serialize)]
struct UpdateReport {
    /// Whether the engine image is up to date.
    up_to_date:          bool,
    /// The verdict of the update check, when an update exists.
    hint:                Option<String>,
    /// The age of the last registry check, in minutes.
    checked_minutes_ago: Option<u64>
}

/// One loaded model in the report.
#[derive(Debug, Serialize)]
struct ModelReport {
    /// The machine-readable id of the model.
    id:           String,
    /// The name the terminal shows.
    label:        String,
    /// The state: `ready` for the big model, `served` for a sidecar.
    state:        &'static str,
    /// The memory the model takes, in bytes.
    memory_bytes: Option<u64>,
    /// The command that stops the model.
    stop_command: String
}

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
            decode_tok_s:           self.decode_tok_s,
            prompt_tok_s:           self.prompt_tok_s,
            prompt_tokens_total:    self.prompt_tokens_total,
            generated_tokens_total: self.generated_tokens_total,
            requests_total:         self.requests_total,
            busy_for_seconds:       self.busy_for_s,
            drafter:                self.drafter.clone(),
            draft_tokens_total:     self.draft_tokens_total,
            draft_accepted_total:   self.draft_accepted_total,
            compact_total:          self.compact_total,
            kv_cache_type:          self.kv_cache_type.clone(),
            kv_pool_positions:      self.kv_pool_positions,
            kv_used_positions:      self.kv_used_positions,
            update:                 UpdateReport {
                up_to_date:          self.update_hint.is_none(),
                hint:                self.update_hint.clone(),
                checked_minutes_ago: update_checked_minutes()
            },
            search:                 match self.search_status {
                SearchStatus::Running => "running",
                SearchStatus::Stopped => "stopped",
                SearchStatus::NotSetup => "not_setup"
            }
        }
    }

    /// The KV cache fill level in percent, when both numbers are known.
    #[must_use]
    pub fn kv_percent(&self) -> Option<u64> {
        let used = self.kv_used_positions?;
        let pool = self.kv_pool_positions?;
        Some(used.saturating_mul(100).checked_div(pool).unwrap_or(0))
    }
}

/// The loaded models of the report, with the memory and the stop command.
fn model_reports(status: &StatusOutput) -> Vec<ModelReport> {
    let mut reports = Vec::new();
    if !status.is_running() {
        return reports;
    }
    let Some(key) = status.model else {
        return reports;
    };

    let npu_only = status.container_status.contains("NPU-only");
    let memory = container_memory(key.container_name());

    if !npu_only {
        let stop = if status.npu_sidecars.is_empty() {
            "xenon start"
        } else {
            "xenon npu serve"
        };
        reports.push(ModelReport {
            id:           key.to_string(),
            label:        key.label().to_string(),
            state:        "ready",
            memory_bytes: memory.engine.map(|kib| kib.saturating_mul(1024)),
            stop_command: stop.to_string()
        });
    }
    for id in &status.npu_sidecars {
        reports.push(ModelReport {
            id:           id.clone(),
            label:        id.clone(),
            state:        "served",
            memory_bytes: crate::registry::npu::model_size_bytes(id),
            stop_command: format!("xenon npu stop {id}")
        });
    }

    reports
}

/// Whether the machine carries a configuration.
///
/// The configuration lives in the machine-level file; a checkout may keep its
/// own `config.env` beside it.
pub fn config_exists() -> bool {
    std::path::Path::new("config.env").is_file() || crate::config::config_fallback_path().is_file()
}
