// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The shapes the report prints: the whole report and the section of it that
//! each part of the machine fills.

use serde::Serialize;

use crate::{
    cli::report::Warning,
    server::status::{
        StatusOutput,
        output::{ModelRowState, ParamDrifts, RowMemory}
    }
};

/// The JSON report of the status: the CLI, the machine, the server, the
/// loaded models, and the warnings.
#[derive(Debug, Serialize)]
pub struct StatusReport {
    /// The version of the JSON contract, for the scripts that read it.
    pub(crate) schema_version: u32,
    /// The CLI itself: its version and its install.
    pub(crate) cli:            CliReport,
    /// The machine and the requirements it meets.
    pub(crate) machine:        MachineReport,
    /// The server, its engine, and its counters.
    pub(crate) server:         ServerReport,
    /// The models the server serves, each resident or loading on request.
    pub(crate) models:         Vec<ModelReport>,
    /// The warnings, each with its code and its fix.
    pub(crate) warnings:       Vec<Warning>
}

/// The CLI section of the report.
#[derive(Debug, Serialize)]
pub struct CliReport {
    /// The version of the CLI binary.
    pub(crate) version:      &'static str,
    /// Where the CLI binary lives.
    pub(crate) install_path: String,
    /// Whether the binary is up to date with the source.
    pub(crate) up_to_date:   bool
}

/// The machine section of the report, in raw bytes and stable keys.
#[derive(Debug, Serialize)]
pub struct MachineReport {
    /// The processor model.
    pub(crate) cpu_model:              String,
    /// The processor thread count.
    pub(crate) cpu_threads:            usize,
    /// The total memory, in bytes.
    pub(crate) memory_total_bytes:     u64,
    /// The memory free right now, in bytes.
    pub(crate) memory_available_bytes: u64,
    /// The graphics card name, when one was found.
    pub(crate) gpu_name:               Option<String>,
    /// The graphics driver, when one was found.
    pub(crate) gpu_driver:             Option<String>,
    /// The graphics memory, in bytes.
    pub(crate) gpu_vram_total_bytes:   Option<u64>,
    /// The unified graphics memory, in bytes.
    pub(crate) gpu_gtt_total_bytes:    Option<u64>,
    /// The accelerator device, when one was found.
    pub(crate) npu_device:             Option<String>,
    /// The accelerator driver, when one was found.
    pub(crate) npu_driver:             Option<String>,
    /// The free disk space, in bytes.
    pub(crate) disk_free_bytes:        Option<u64>,
    /// The total disk space, in bytes.
    pub(crate) disk_total_bytes:       Option<u64>,
    /// The kernel release.
    pub(crate) kernel_release:         String,
    /// The container runtime, when one was found.
    pub(crate) runtime:                Option<String>,
    /// Every requirement, with the state the machine meets it in.
    pub(crate) requirements:           Vec<RequirementReport>
}

/// One machine requirement in the report.
#[derive(Debug, Serialize)]
pub struct RequirementReport {
    /// What the requirement is.
    pub(crate) name:  &'static str,
    /// The state: `met`, `warning`, or `missing`.
    pub(crate) state: &'static str,
    /// What to do when the requirement is not met.
    pub(crate) fix:   Option<String>
}

/// The server section of the report.
#[derive(Debug, Serialize)]
pub struct ServerReport {
    /// Whether the server container runs.
    pub(crate) running:                 bool,
    /// The container status text, when it runs.
    pub(crate) container_status:        Option<String>,
    /// The engine version, `null` when a Loom program runs on the package's
    /// own runtime, which the image version never names.
    pub(crate) version:                 Option<String>,
    /// The kind of the Loom program package the checkpoint names — `text`,
    /// `speech`, `recognition`, `image`, `mesh`, or `embedding` — read
    /// from the package's own manifest; `null` when the checkpoint names
    /// no package or the manifest names no kind.
    pub(crate) loom_kind:               Option<&'static str>,
    /// The request fields the Loom program package refuses — each a field
    /// the server answers with a 400 that names it — read from the
    /// package's own artifacts; `null` when the checkpoint names no text
    /// package or token mode keeps halogen's own path.
    pub(crate) loom_refusals:           Option<Vec<&'static str>>,
    /// The port the server answers on.
    pub(crate) port:                    u16,
    /// The last model the server served.
    pub(crate) last_used_model:         Option<String>,
    /// The context the engine started with, in tokens.
    pub(crate) context_tokens:          Option<u64>,
    /// Whether vision is enabled.
    pub(crate) vision:                  Option<bool>,
    /// The chat slots the engine serves.
    pub(crate) slots:                   Option<u32>,
    /// The requests in flight.
    pub(crate) in_flight:               Option<u32>,
    /// The requests queued.
    pub(crate) queued:                  Option<u32>,
    /// The decode speed, in tokens per second.
    pub(crate) decode_tok_s:            Option<f64>,
    /// The prefill speed, in tokens per second.
    pub(crate) prompt_tok_s:            Option<f64>,
    /// The prompt tokens served since the start.
    pub(crate) prompt_tokens_total:     Option<f64>,
    /// The tokens generated since the start.
    pub(crate) generated_tokens_total:  Option<f64>,
    /// The requests the engine completed since its start.
    pub(crate) requests_total:          Option<u64>,
    /// How long the oldest request in flight has been running, in seconds.
    pub(crate) busy_for_seconds:        Option<f64>,
    /// The speculative drafter the engine uses, such as `mtp`.
    pub(crate) drafter:                 Option<String>,
    /// The draft tokens the drafter proposed since its start.
    pub(crate) draft_tokens_total:      Option<f64>,
    /// The draft tokens the engine accepted since its start.
    pub(crate) draft_accepted_total:    Option<f64>,
    /// The KV pool compaction events since the engine start.
    pub(crate) compact_total:           Option<u64>,
    /// The KV cache dtype.
    pub(crate) kv_cache_type:           Option<String>,
    /// The KV cache pool, in positions.
    pub(crate) kv_pool_positions:       Option<u64>,
    /// The KV cache positions in use.
    pub(crate) kv_used_positions:       Option<u64>,
    /// Whether the server saves its cache into the folder on disk — `true`
    /// when `HALOGEN_CACHE_DIR` names one and the server reports the tier on;
    /// `null` when the metrics answer no such counter.
    pub(crate) cache_disk_enabled:      Option<bool>,
    /// The bytes the cache folder holds.
    pub(crate) cache_disk_bytes:        Option<u64>,
    /// The bytes the cache folder may hold, `0` when it is unbounded.
    pub(crate) cache_disk_budget_bytes: Option<u64>,
    /// The requests the folder served instead of a re-read.
    pub(crate) cache_disk_hits_total:   Option<u64>,
    /// The engine image against the upstream registry.
    pub(crate) update:                  UpdateReport,
    /// The web search service: `running`, `stopped`, or `not_setup`.
    pub(crate) search:                  &'static str,
    /// The engine parameters compared between the running server and the
    /// next start — `context`, `slots`, and `kv_pool_positions`, each with
    /// the value the engine runs now, the value the settings pin for the
    /// next start, and whether the two differ.
    pub(crate) params:                  ParamDrifts
}

/// The update section of the report.
#[derive(Debug, Serialize)]
pub struct UpdateReport {
    /// Whether the engine image is up to date.
    pub(crate) up_to_date:          bool,
    /// The verdict of the update check, when an update exists.
    pub(crate) hint:                Option<String>,
    /// The age of the last registry check, in minutes.
    pub(crate) checked_minutes_ago: Option<u64>
}

/// One loaded model in the report.
#[derive(Debug, Serialize)]
pub struct ModelReport {
    /// The machine-readable id of the model.
    pub(crate) id:           String,
    /// The name the terminal shows.
    pub(crate) label:        String,
    /// The state: `ready` for the main model, `resident` for a model the
    /// engine holds in memory, `on_request` for one that loads on its
    /// first request.
    pub(crate) state:        &'static str,
    /// The memory the model takes, in bytes.
    pub(crate) memory_bytes: Option<u64>,
    /// The command that stops the model, or an em dash when there is
    /// nothing to stop.
    pub(crate) stop_command: String,
    /// The weights folder the model runs from, when it is an added model.
    pub(crate) source:       Option<String>
}

/// The models of the report — every id the server serves — with the memory
/// and the stop command.
pub fn model_reports(status: &StatusOutput) -> Vec<ModelReport> {
    status
        .model_rows()
        .into_iter()
        .map(|row| ModelReport {
            id:           row.id,
            label:        row.label,
            state:        match row.state {
                ModelRowState::Ready => "ready",
                ModelRowState::Resident => "resident",
                ModelRowState::OnRequest => "on_request"
            },
            memory_bytes: match row.memory {
                RowMemory::Bytes(bytes) => Some(bytes),
                RowMemory::Unknown | RowMemory::Unreadable => None
            },
            stop_command: row.stop_command,
            source:       row.source
        })
        .collect()
}
