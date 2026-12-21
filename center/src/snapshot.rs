// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! One immutable snapshot of the machine: the status document, the fleet,
//! the memory plan, the updates, and the log, assembled on the poll thread.

use std::{
    fs::{metadata, read_dir, read_to_string},
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    time::SystemTime
};

use fleet_models::status::StatusDocument;
use gpui::Rgba;
use xenon::{
    cli::handlers::pretty_log::{Entry, entries_whole},
    config::{self, Config},
    error::AppResult,
    fleet::{FleetModel, FleetState, view},
    model_catalog::{self, Device},
    server::{StatusOutput, log_dir, server_status, widget_dir},
    system::machine::{self, MachineInfo},
    weights::gibibytes_f64
};

use crate::{
    sensors::{cpu_busy, cpu_clock_mhz, cpu_temp_c, gpu_clock_mhz},
    strings::t,
    theme::Theme
};

/// The bytes of one gibibyte.
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
/// The KV pool the plan assumes when neither the server nor the config
/// answers a size.
const DEFAULT_KV_POSITIONS: u64 = 524_288;
/// The bytes one KV position of the flash model costs — the mockup's
/// estimate, not a measurement.
const KV_POSITION_BYTES: f64 = 29_491.2;
/// The vision tower's share on top of the weights.
const VISION_GIB: f64 = 0.84;
/// The working set the flash model keeps beside its weights.
const WORK_FLASH_GIB: f64 = 8.1;
/// The working set every other big model keeps.
const WORK_OTHER_GIB: f64 = 4.0;
/// Free memory under this many GiB flags the plan as low.
const LOW_FREE_GIB: f64 = 10.0;
/// The bytes of the newest log the journal reads.
const LOG_TAIL_BYTES: u64 = 131_072;
/// The state file the widget timer writes, holding the windowed rates.
const STATUS_DOCUMENT: &str = "status.env";

/// One segment of the memory bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Seg {
    /// The locale text the legend shows.
    pub label: String,
    /// The share of memory the segment holds, in GiB.
    pub gib:   f64,
    /// The bar colour the segment draws in.
    pub color: Rgba
}

/// The memory plan of one snapshot.
#[derive(Debug, Clone, Default)]
pub struct MemPlan {
    /// The six bar segments, weights first, free last.
    pub segments:  Vec<Seg>,
    /// Everything the machine uses, in GiB.
    pub used_gib:  f64,
    /// The total memory, in GiB.
    pub total_gib: f64,
    /// Whether free memory fell under the low threshold.
    pub low:       bool
}

/// The four KPIs of the top bar; `None` renders as «—».
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Kpis {
    /// The decode speed of the running server, tok/s.
    pub decode:    Option<f64>,
    /// The prefill speed of the running server, tok/s.
    pub prefill:   Option<f64>,
    /// The requests being served.
    pub in_flight: Option<u32>,
    /// The requests waiting.
    pub queued:    Option<u32>,
    /// The prompt-cache hit share; `None` until the lib carries a counter.
    pub cache_hit: Option<f64>
}

/// The state of one update row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateKind {
    /// An update is available.
    Update,
    /// The installed state is current.
    Current,
    /// The row is pinned to its installed state.
    Pinned,
    /// The row belongs to the user's own weights.
    Own
}

/// One fact about an updatable piece, as the status document carries it.
#[derive(Debug, Clone)]
pub struct UpdateFact {
    /// The stable key the view maps to locale text.
    pub name:      &'static str,
    /// The installed version text.
    pub installed: String,
    /// The latest version text, `None` when nothing newer is known.
    pub latest:    Option<String>,
    /// Whether the piece is user-supplied.
    pub custom:    bool,
    /// The freshness verdict, when the lib answers one.
    pub fresh:     Option<String>
}

/// One rendered row of the updates panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRow {
    /// The stable key the view maps to locale text.
    pub name:      String,
    /// The installed version text.
    pub installed: String,
    /// The latest version text, empty when none is known.
    pub latest:    String,
    /// The state the row renders in.
    pub kind:      UpdateKind
}

/// One journal line, coloured by its tag.
#[derive(Debug, Clone, PartialEq)]
pub struct LogRow {
    /// The tag the row draws in its colour, empty when the line carries
    /// none.
    pub tag:     String,
    /// The log text, cleaned by the lib's pretty log.
    pub message: String,
    /// The colour the tag draws in.
    pub color:   Rgba
}

/// The windowed rates: the speed of the stretch that just ran, as the
/// widget timer measured them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rates {
    /// The decode speed of the last window, tok/s.
    pub decode:     Option<f64>,
    /// The prefill speed of the last window, tok/s.
    pub prompt:     Option<f64>,
    /// The moment of the newest KV compaction, ms since the epoch, 0 when
    /// none is known.
    pub compact_ms: u64
}

/// One immutable snapshot of the machine, published by the poll thread.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// When the snapshot was taken, ms since the epoch.
    pub taken_ms:  u64,
    /// The status document of the server.
    pub status:    StatusOutput,
    /// The fleet as the lib sees it.
    pub fleet:     Vec<FleetModel>,
    /// The machine specs.
    pub machine:   MachineInfo,
    /// The config the snapshot was built from.
    pub config:    Config,
    /// The four KPIs.
    pub kpis:      Kpis,
    /// The memory plan.
    pub mem:       MemPlan,
    /// The update rows.
    pub updates:   Vec<UpdateRow>,
    /// The journal lines.
    pub log:       Vec<LogRow>,
    /// The windowed rates.
    pub rates:     Rates,
    /// The live CPU sensor readings: clock in MHz, package temperature
    /// in °C, and the busy share in 0.0–1.0. Each stays `None` when the
    /// kernel exposes no source.
    pub cpu_clock: Option<f64>,
    pub cpu_temp:  Option<f64>,
    pub cpu_busy:  Option<f64>,
    /// The GPU core clock in MHz, from the amdgpu hwmon.
    pub gpu_clock: Option<f64>,
    /// The graphics card telemetry the poll thread read once: the load,
    /// the power, the temperatures, and the VRAM and GTT figures. `None`
    /// when no card answered.
    pub gpu:       Option<fleet_models::telemetry::GpuTelemetry>,
    /// The theme the views paint with: the mockup palette, or the
    /// desktop colors palette when a shell wrote one.
    pub theme:     Theme
}

/// The four KPIs of one status document. The cache KPI stays `None`: the
/// prompt-cache hit share has no counter in the lib yet, so the panel
/// shows «—» until it does.
#[must_use]
pub const fn kpis_of(status: &StatusOutput) -> Kpis {
    Kpis {
        decode:    status.decode_tok_s,
        prefill:   status.prompt_tok_s,
        in_flight: status.in_flight,
        queued:    status.queued,
        cache_hit: None
    }
}

/// The KV cost factor of one big model against the flash baseline, from
/// the mockup's per-model table.
fn kv_factor(name: &str) -> f64 {
    match name {
        "qwen27b" | "qwen4-35b" => 0.4,
        "flint" => 0.5,
        "inkling" => 0.6,
        _ => 1.0
    }
}

/// The working set the named big model keeps beside its weights.
fn work_gib(name: &str) -> f64 {
    if name == "qwen3.8" {
        WORK_FLASH_GIB
    } else {
        WORK_OTHER_GIB
    }
}

/// One labelled segment of the memory bar.
fn segment(key: &str, gib: f64, color: Rgba) -> Seg {
    Seg {
        label: t(key),
        gib,
        color
    }
}

/// The memory plan of one machine: the six segments of the bar, the used
/// total, and the low flag. A down server carries the system segment
/// only, the way the mockup draws it.
#[must_use]
pub fn mem_plan(
    config: &Config,
    status: &StatusOutput,
    machine: &MachineInfo,
    fleet: &[FleetModel],
    theme: &Theme
) -> MemPlan {
    let total_gib = gibibytes_f64(machine.memory.total);
    let used_gib = gibibytes_f64(
        machine
            .memory
            .total
            .saturating_sub(machine.memory.available)
    );
    let (weights_gib, kv_gib, work, npu_gib) =
        status.model.map_or((0.0, 0.0, 0.0, 0.0), |model| {
            let name = model.as_str();
            let weights = model_catalog::info(name).map_or(0.0, |entry| entry.gib)
                + status
                    .vision
                    .map_or(0.0, |on| if on { VISION_GIB } else { 0.0 });
            let positions = status
                .kv_pool_positions
                .or(config.halogen_kv_pool_positions)
                .unwrap_or(DEFAULT_KV_POSITIONS);
            let kv8 = if config.halogen_kv8 == Some(true) {
                0.5
            } else {
                1.0
            };
            let kv = f64::from(u32::try_from(positions).unwrap_or(u32::MAX))
                * KV_POSITION_BYTES
                * kv_factor(name)
                * kv8
                / GIB;
            let npu = fleet
                .iter()
                .filter(|model| {
                    model.device == Device::Npu && model.state == FleetState::Installed
                })
                .filter_map(|model| model_catalog::info(&model.name))
                .map(|entry| entry.gib)
                .sum::<f64>();
            (weights, kv, work_gib(name), npu)
        });
    let model_gib = weights_gib + kv_gib + work + npu_gib;
    let system_gib = (used_gib - model_gib).max(0.0);
    let free_gib = total_gib - used_gib;
    MemPlan {
        segments: vec![
            segment("mem.weights", weights_gib, theme.seg_weights),
            segment("mem.kv", kv_gib, theme.seg_kv),
            segment("mem.working", work, theme.seg_work),
            segment("mem.npu", npu_gib, theme.seg_npu),
            segment("mem.system", system_gib, theme.seg_system),
            segment("mem.free", free_gib, theme.seg_free),
        ],
        used_gib,
        total_gib,
        low: free_gib < LOW_FREE_GIB
    }
}

/// The state one fact renders in: a custom piece is the user's own, a
/// freshness verdict answers first, a piece with no known latest is
/// pinned, and anything else compares versions.
fn kind_of(fact: &UpdateFact) -> UpdateKind {
    if fact.custom {
        UpdateKind::Own
    } else if fact.fresh.as_deref() == Some("current") {
        UpdateKind::Current
    } else if fact.fresh.as_deref() == Some("changed") {
        UpdateKind::Update
    } else if fact.latest.is_none() {
        UpdateKind::Pinned
    } else if fact.latest.as_deref() == Some(fact.installed.as_str()) {
        UpdateKind::Current
    } else {
        UpdateKind::Update
    }
}

/// The update rows of the facts, in the mockup's five states.
#[must_use]
pub fn updates_of(facts: &[UpdateFact]) -> Vec<UpdateRow> {
    facts
        .iter()
        .map(|fact| UpdateRow {
            name:      fact.name.to_string(),
            installed: fact.installed.clone(),
            latest:    fact.latest.clone().unwrap_or_default(),
            kind:      kind_of(fact)
        })
        .collect()
}

/// The update facts the status document carries: the engine image against
/// the upstream registry, and the weights freshness. A missing image hint
/// reads as up to date, the way the CLI status line reads it.
fn facts_of(status: &StatusOutput) -> Vec<UpdateFact> {
    let mut facts = Vec::new();
    if let Some(version) = &status.version {
        facts.push(UpdateFact {
            name:      "server",
            installed: version.clone(),
            latest:    status.update_hint.clone(),
            custom:    false,
            fresh:     status
                .update_hint
                .as_ref()
                .map_or_else(|| Some("current".to_string()), |_| None)
        });
    }
    if let Some(fresh) = &status.weights_freshness {
        facts.push(UpdateFact {
            name:      "checkpoint",
            installed: String::new(),
            latest:    None,
            custom:    false,
            fresh:     Some(fresh.clone())
        });
    }
    facts
}

/// The tag and colour one log line carries. Every line carries a tag:
/// the engine categories draw their own colours, a line whose text opens
/// with a `source:` prefix tags itself with that source, and anything
/// else falls back to the muted `log` tag.
fn tag_of(text: &str, theme: &Theme) -> (String, Rgba) {
    let known: &[(&str, &str, Rgba)] = &[
        ("serve_api", "serve_api", theme.gpu),
        ("flash_serve", "flash_serve", theme.seg_work),
        ("kv", "kv", theme.seg_kv),
        ("npu", "npu", theme.npu),
        ("health", "health", theme.green),
        ("READY", "ready", theme.text),
        ("halogen", "halogen", theme.cpu),
        ("HALOGEN", "halogen", theme.cpu),
        ("checkpoint", "checkpoint", theme.amber),
        ("overlay", "overlay", theme.warn_fg),
        ("startup", "startup", theme.dim)
    ];
    for (needle, tag, color) in known {
        if text.contains(needle) {
            return ((*tag).to_string(), *color);
        }
    }
    if let Some((source, _)) = text.split_once(": ") {
        let source = source.trim();
        if !source.is_empty() && source.chars().count() <= 16 {
            return (source.to_string(), theme.muted);
        }
    }
    ("log".to_string(), theme.muted)
}

/// The journal rows of the log entries.
///
/// The lines carry no timestamps: the lib's pretty log strips them while
/// it cleans the text. A message that opens with its own tag drops that
/// prefix, so the line never reads its tag twice.
#[must_use]
pub fn log_rows(entries: &[Entry], theme: &Theme) -> Vec<LogRow> {
    entries
        .iter()
        .map(|entry| {
            let (tag, color) = tag_of(&entry.text, theme);
            let message = entry
                .text
                .strip_prefix(&format!("{tag}: "))
                .map_or_else(|| entry.text.clone(), str::to_string);
            LogRow {
                tag,
                message,
                color
            }
        })
        .collect()
}

/// The newest log file of the server, when the log directory holds one.
fn newest_log() -> Option<PathBuf> {
    read_dir(log_dir())
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .max_by_key(|path| metadata(path).and_then(|meta| meta.modified()).ok())
}

/// The recent tail of the newest log as text, empty when no log exists.
fn log_tail() -> String {
    newest_log()
        .and_then(|path| std::fs::File::open(&path).ok())
        .and_then(|mut file| {
            let len = file.metadata().map(|meta| meta.len()).ok()?;
            file.seek(SeekFrom::Start(len.saturating_sub(LOG_TAIL_BYTES)))
                .ok()?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).ok()?;
            Some(bytes)
        })
        .map_or_else(String::new, |bytes| {
            String::from_utf8_lossy(&bytes).into_owned()
        })
}

/// The windowed rates the widget timer last measured, read from its
/// status document; default rates when the document does not exist.
fn window_rates() -> Rates {
    let text = read_to_string(widget_dir().join(STATUS_DOCUMENT)).unwrap_or_default();
    let document = StatusDocument::parse(&text);
    Rates {
        decode:     document.decode_window(),
        prompt:     document.prompt_window(),
        compact_ms: document.get("COMPACT_MS").parse().unwrap_or(0)
    }
}

/// The milliseconds since the epoch, zero when the clock reads before it.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(0))
}

/// The machine settings read fresh from disk: every poll tick asks again,
/// so a config written elsewhere reaches the views on the next tick.
#[must_use]
pub fn current_config() -> Config {
    config::load_machine_settings().unwrap_or_default()
}

/// One snapshot of everything the center shows, assembled from the live
/// machine. Runs on the poll thread; the UI only ever reads the result.
///
/// # Errors
///
/// Propagates the status query: the poll thread keeps the last good
/// snapshot and retries on the next tick.
pub async fn build() -> AppResult<Snapshot> {
    let config = current_config();
    let status = server_status(&config).await?;
    let fleet = view(&config, status.model);
    let machine = machine::detect(None);
    let kpis = kpis_of(&status);
    let theme = Theme::live();
    let mem = mem_plan(&config, &status, &machine, &fleet, &theme);
    let updates = updates_of(&facts_of(&status));
    let log = log_rows(&entries_whole(&log_tail()), &theme);
    let rates = window_rates();
    let gpu = fleet_models::telemetry::first_device()
        .map(|device| fleet_models::telemetry::read(&device))
        .and_then(|telemetry| telemetry.gpu);
    Ok(Snapshot {
        taken_ms: now_ms(),
        status,
        fleet,
        machine,
        config: config.clone(),
        kpis,
        mem,
        updates,
        log,
        rates,
        cpu_clock: cpu_clock_mhz(),
        cpu_temp: cpu_temp_c(),
        cpu_busy: cpu_busy(),
        gpu_clock: gpu_clock_mhz(),
        gpu,
        theme
    })
}

/// A snapshot built from default parts, for the app-loop and poll tests.
#[cfg(test)]
pub(crate) fn fixture() -> Snapshot {
    use xenon::system::machine::{CpuInfo, KernelInfo, MemoryInfo};

    Snapshot {
        taken_ms:  0,
        status:    StatusOutput::default(),
        fleet:     vec![],
        machine:   MachineInfo {
            cpu:     CpuInfo {
                model:   "test".to_string(),
                threads: 32
            },
            memory:  MemoryInfo {
                total:     128 << 30,
                available: 122 << 30,
                swap:      0
            },
            gpu:     None,
            npu:     None,
            disk:    None,
            kernel:  KernelInfo {
                release:    "test".to_string(),
                parameters: vec![]
            },
            runtime: None
        },
        config:    Config::default(),
        kpis:      Kpis::default(),
        mem:       MemPlan::default(),
        updates:   vec![],
        log:       vec![],
        rates:     Rates::default(),
        cpu_clock: None,
        cpu_temp:  None,
        cpu_busy:  None,
        gpu_clock: None,
        gpu:       None,
        theme:     Theme::default()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env::{current_dir, set_current_dir, temp_dir},
        fs::{create_dir_all, write}
    };

    use xenon::{
        cli::handlers::pretty_log::{Entry, Level},
        config::Config,
        fleet::{FleetModel, FleetState},
        model_catalog::Device,
        registry::models::ModelKey,
        server::StatusOutput,
        system::machine::{CpuInfo, KernelInfo, MachineInfo, MemoryInfo}
    };

    use super::*;
    use crate::{
        strings::t,
        theme,
        theme::{SEG_FREE, SEG_KV, SEG_NPU, SEG_SYSTEM, SEG_WEIGHTS, SEG_WORK, Theme}
    };

    const GIB_BYTES: u64 = 1 << 30;

    fn machine(total_gib: u64, available_gib: u64) -> MachineInfo {
        MachineInfo {
            cpu:     CpuInfo {
                model:   "test".to_string(),
                threads: 32
            },
            memory:  MemoryInfo {
                total:     total_gib * GIB_BYTES,
                available: available_gib * GIB_BYTES,
                swap:      0
            },
            gpu:     None,
            npu:     None,
            disk:    None,
            kernel:  KernelInfo {
                release:    "test".to_string(),
                parameters: vec![]
            },
            runtime: None
        }
    }

    fn big(name: &str, state: FleetState, active: bool) -> FleetModel {
        FleetModel {
            name: name.to_string(),
            label: name.to_string(),
            tasks: vec![],
            device: Device::Gpu,
            state,
            active
        }
    }

    fn npu_installed(name: &str) -> FleetModel {
        FleetModel {
            name:   name.to_string(),
            label:  name.to_string(),
            tasks:  vec![],
            device: Device::Npu,
            state:  FleetState::Installed,
            active: false
        }
    }

    #[test]
    fn the_memory_plan_splits_the_page_into_six_segments() {
        let config = Config::default();
        let status = StatusOutput {
            model: Some(ModelKey::Qwen),
            kv_pool_positions: Some(524_288),
            vision: Some(false),
            ..Default::default()
        };
        let machine = machine(128, 37);
        let fleet = vec![big("qwen3.8", FleetState::Running, true)];
        let plan = mem_plan(&config, &status, &machine, &fleet, &Theme::default());
        assert_eq!(plan.segments.len(), 6);
        assert_eq!(plan.segments[0].label, t("mem.weights"));
        assert_ne!(t("mem.weights"), "mem.weights");
        assert_eq!(plan.segments[0].color, SEG_WEIGHTS);
        assert_eq!(plan.segments[1].label, t("mem.kv"));
        assert_eq!(plan.segments[1].color, SEG_KV);
        assert_eq!(plan.segments[2].label, t("mem.working"));
        assert_eq!(plan.segments[2].color, SEG_WORK);
        assert_eq!(plan.segments[3].label, t("mem.npu"));
        assert_eq!(plan.segments[3].color, SEG_NPU);
        assert_eq!(plan.segments[4].label, t("mem.system"));
        assert_eq!(plan.segments[4].color, SEG_SYSTEM);
        assert_eq!(plan.segments[5].label, t("mem.free"));
        assert_eq!(plan.segments[5].color, SEG_FREE);
        assert!((plan.segments[0].gib - 62.1).abs() < 0.01, "weights");
        assert!((plan.segments[1].gib - 14.4).abs() < 0.1, "kv");
        assert!((plan.segments[2].gib - 8.1).abs() < 0.01, "work");
        assert!((plan.segments[3].gib).abs() < 0.01, "npu");
        assert!((plan.segments[4].gib - 6.4).abs() < 0.1, "system");
        assert!((plan.segments[5].gib - 37.0).abs() < 0.1, "free");
        assert!((plan.used_gib - 91.0).abs() < 0.1);
        assert!((plan.total_gib - 128.0).abs() < 0.01);
        assert!(!plan.low);
    }

    #[test]
    fn the_config_reads_fresh_every_call() {
        let dir_a = temp_dir().join("xenon-center-fresh-a");
        let dir_b = temp_dir().join("xenon-center-fresh-b");
        create_dir_all(&dir_a).expect("temp dir");
        create_dir_all(&dir_b).expect("temp dir");
        write(dir_a.join("config.env"), "HALOGEN_KV8=true\n").expect("write");
        write(dir_b.join("config.env"), "").expect("write");
        let original = current_dir().expect("the cwd");
        set_current_dir(&dir_a).expect("enter a");
        let on = current_config().halogen_kv8;
        set_current_dir(&dir_b).expect("enter b");
        let off = current_config().halogen_kv8;
        set_current_dir(original).expect("restore");
        assert_eq!(on, Some(true));
        assert_eq!(off, None);
    }

    #[test]
    fn the_eight_bit_kv_cache_halves_the_kv_segment() {
        let off = Config {
            halogen_kv8: Some(false),
            ..Default::default()
        };
        let on = Config {
            halogen_kv8: Some(true),
            ..Default::default()
        };
        let status = StatusOutput {
            model: Some(ModelKey::Qwen),
            kv_pool_positions: Some(524_288),
            vision: Some(false),
            ..Default::default()
        };
        let machine = machine(128, 37);
        let fleet = vec![big("qwen3.8", FleetState::Running, true)];
        let full = mem_plan(&off, &status, &machine, &fleet, &Theme::default());
        let half = mem_plan(&on, &status, &machine, &fleet, &Theme::default());
        assert!((full.segments[1].gib - 14.4).abs() < 0.1, "kv baseline");
        assert!(
            (half.segments[1].gib - 7.2).abs() < 0.1,
            "the 8-bit cache keeps 8-bit keys and values, nearly half the memory"
        );
    }

    #[test]
    fn the_system_segment_excludes_the_model_footprint_on_a_unified_pool() {
        let config = Config::default();
        let status = StatusOutput {
            model: Some(ModelKey::Qwen),
            kv_pool_positions: Some(524_288),
            vision: Some(false),
            ..Default::default()
        };
        let machine = machine(128, 100);
        let fleet = vec![big("qwen3.8", FleetState::Running, true)];
        let plan = mem_plan(&config, &status, &machine, &fleet, &Theme::default());
        assert!(
            (plan.segments[4].gib).abs() < 0.01,
            "the model footprint already sits inside the used total, so system drops to zero"
        );
        assert!(
            (plan.segments[5].gib - 100.0).abs() < 0.1,
            "free is what meminfo calls available"
        );
    }

    #[test]
    fn the_memory_plan_counts_installed_specialists() {
        let config = Config::default();
        let status = StatusOutput {
            model: Some(ModelKey::Qwen),
            kv_pool_positions: Some(262_144),
            ..Default::default()
        };
        let machine = machine(128, 122);
        let fleet = vec![
            big("qwen3.8", FleetState::Running, true),
            npu_installed("qwen3-embedding-0.6b"),
            npu_installed("qwen3-reranker-0.6b"),
        ];
        let plan = mem_plan(&config, &status, &machine, &fleet, &Theme::default());
        assert!(
            (plan.segments[3].gib - 1.6).abs() < 0.01,
            "npu segment sums the installed specialists, the catalog carries 0.8 GiB each"
        );
    }

    #[test]
    fn a_down_server_yields_system_only_memory_and_dashes() {
        let config = Config::default();
        let status = StatusOutput::default();
        let machine = machine(128, 122);
        let plan = mem_plan(&config, &status, &machine, &[], &Theme::default());
        assert!((plan.segments[0].gib).abs() < 0.01, "weights");
        assert!((plan.segments[1].gib).abs() < 0.01, "kv");
        assert!((plan.segments[2].gib).abs() < 0.01, "work");
        assert!((plan.segments[3].gib).abs() < 0.01, "npu");
        assert!((plan.segments[4].gib - 6.0).abs() < 0.01, "system");
        assert!((plan.segments[5].gib - 122.0).abs() < 0.01, "free");
        assert!((plan.used_gib - 6.0).abs() < 0.01);
        assert!(!plan.low);
        let kpis = kpis_of(&status);
        assert_eq!(kpis.decode, None);
        assert_eq!(kpis.prefill, None);
        assert_eq!(kpis.in_flight, None);
        assert_eq!(kpis.queued, None);
        assert_eq!(kpis.cache_hit, None);
    }

    #[test]
    fn the_journal_gives_every_engine_category_its_own_colour() {
        let theme = Theme::default();
        let cases = [
            ("[serve_api] serve_api: request", "serve_api"),
            ("[flash_serve] flash_serve: gen", "flash_serve"),
            ("[kv] kv pool: host RAM", "kv"),
            ("[npu] halogen npu: the Flash", "npu"),
            ("halogen: halogen-flash-server", "halogen"),
            ("READY hidden 1024 layers", "ready"),
            ("checkpoint: mapped 16", "checkpoint"),
            ("overlay: 36 tensors", "overlay"),
            ("startup [ 3.4 s] wait", "startup"),
            ("a free-form line", "log"),
            ("lookup table: 5 decode steps", "lookup table"),
            ("ERROR: something failed", "ERROR")
        ];
        for (text, tag) in cases {
            assert_eq!(tag_of(text, &theme).0, tag, "tag of {text}");
        }
        let colours: Vec<Rgba> = cases[..9]
            .iter()
            .map(|(text, _)| tag_of(text, &theme).1)
            .collect();
        for (i, a) in colours.iter().enumerate() {
            for b in colours.iter().skip(i + 1) {
                assert_ne!(
                    (a.r, a.g, a.b, a.a),
                    (b.r, b.g, b.b, b.a),
                    "two categories share a colour"
                );
            }
        }
    }

    #[test]
    fn the_low_flag_tracks_free_under_ten_gib() {
        let config = Config::default();
        let status = StatusOutput::default();
        let machine = machine(128, 5);
        let plan = mem_plan(&config, &status, &machine, &[], &Theme::default());
        assert!(plan.low);
    }

    #[test]
    fn kpis_carry_the_running_rates() {
        let status = StatusOutput {
            model: Some(ModelKey::Qwen),
            in_flight: Some(2),
            queued: Some(1),
            decode_tok_s: Some(70.4),
            prompt_tok_s: Some(1876.0),
            ..Default::default()
        };
        let kpis = kpis_of(&status);
        assert_eq!(kpis.decode, Some(70.4));
        assert_eq!(kpis.prefill, Some(1876.0));
        assert_eq!(kpis.in_flight, Some(2));
        assert_eq!(kpis.queued, Some(1));
        assert_eq!(kpis.cache_hit, None);
    }

    #[test]
    fn updates_of_maps_every_freshness_state() {
        let rows = updates_of(&[
            UpdateFact {
                name:      "image",
                installed: "0.21.0".to_string(),
                latest:    Some("0.23.4".to_string()),
                custom:    false,
                fresh:     None
            },
            UpdateFact {
                name:      "ckpt",
                installed: "v1".to_string(),
                latest:    Some("v2".to_string()),
                custom:    false,
                fresh:     Some("changed".to_string())
            },
            UpdateFact {
                name:      "q4",
                installed: "ht4".to_string(),
                latest:    Some("ht4".to_string()),
                custom:    false,
                fresh:     Some("current".to_string())
            },
            UpdateFact {
                name:      "flint",
                installed: "ht4".to_string(),
                latest:    None,
                custom:    false,
                fresh:     None
            },
            UpdateFact {
                name:      "lfm",
                installed: "свои".to_string(),
                latest:    None,
                custom:    true,
                fresh:     None
            }
        ]);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].kind, UpdateKind::Update);
        assert_eq!(rows[1].kind, UpdateKind::Update);
        assert_eq!(rows[2].kind, UpdateKind::Current);
        assert_eq!(rows[3].kind, UpdateKind::Pinned);
        assert_eq!(rows[4].kind, UpdateKind::Own);
        assert_eq!(rows[0].latest, "0.23.4");
        assert_eq!(rows[3].latest, "");
    }

    #[test]
    fn log_rows_colour_each_tag_the_mockup_names() {
        let rows = log_rows(
            &[
                Entry {
                    level: Level::Info,
                    text:  "serve_api POST /v1/chat/completions".to_string()
                },
                Entry {
                    level: Level::Info,
                    text:  "flash_serve ready".to_string()
                },
                Entry {
                    level: Level::Info,
                    text:  "kv pool compacted 12 positions".to_string()
                },
                Entry {
                    level: Level::Info,
                    text:  "npu sidecar listening".to_string()
                },
                Entry {
                    level: Level::Success,
                    text:  "health: all probes ok".to_string()
                },
                Entry {
                    level: Level::Info,
                    text:  "weights loaded".to_string()
                }
            ],
            &Theme::default()
        );
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].color, theme::GPU);
        assert_eq!(rows[1].color, SEG_WORK);
        assert_eq!(rows[2].color, SEG_KV);
        assert_eq!(rows[2].tag, "kv");
        assert_eq!(rows[3].color, theme::NPU);
        assert_eq!(rows[4].color, theme::GREEN);
        assert_eq!(rows[5].color, theme::MUTED);
    }

    #[test]
    fn a_line_never_reads_its_tag_twice() {
        let rows = log_rows(
            &[
                Entry {
                    level: Level::Info,
                    text:  "serve_api: mtp 391 tok in 3.59s".to_string()
                },
                Entry {
                    level: Level::Success,
                    text:  "health: all probes ok".to_string()
                }
            ],
            &Theme::default()
        );
        assert_eq!(rows[0].tag, "serve_api");
        assert_eq!(rows[0].message, "mtp 391 tok in 3.59s");
        assert_eq!(rows[1].tag, "health");
        assert_eq!(rows[1].message, "all probes ok");
    }

    #[test]
    fn every_line_carries_a_tag_even_without_a_known_category() {
        let rows = log_rows(
            &[
                Entry {
                    level: Level::Info,
                    text:  "weights loaded".to_string()
                },
                Entry {
                    level: Level::Info,
                    text:  "lookup table: 5 decode steps waited".to_string()
                }
            ],
            &Theme::default()
        );
        assert_eq!(rows[0].tag, "log");
        assert_eq!(rows[0].message, "weights loaded");
        assert_eq!(rows[1].tag, "lookup table");
        assert_eq!(rows[1].message, "5 decode steps waited");
    }
}
