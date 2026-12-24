// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The checks a preset has to pass before the next start uses it.
//!
//! Every threshold here is a documented one: the position cost and the
//! resident weights per model come from the upstream model pages, the
//! working memory from the configuration page, the caps and the
//! answer-changing opt-ins from FLAGS.md. The check is arithmetic, not
//! policy: it says what the upstream refuses and what the upstream warns
//! about, and leaves taste to the user.

use std::fs::read_to_string;

use crate::{
    model_catalog::info,
    preset::Preset,
    registry::{gibibytes, local::load, models::ModelKey}
};

mod thresholds;

use thresholds::{check_budget, check_caps, check_context, check_npu};

/// The host memory the server leaves for the OS and the file cache.
pub(super) const HOST_RESERVE_GIB: f64 = 20.0;

/// The memory one KV position takes, per model, with and without the 8-bit
/// cache, in KiB. `None` means the upstream publishes no constant and the
/// server sizes the pool itself.
#[derive(Debug, Clone, Copy)]
pub struct PositionCost {
    /// Normal (16-bit) cache position cost in KiB.
    pub normal: Option<f64>,
    /// 8-bit cache position cost in KiB.
    pub kv8:    Option<f64>
}

const POSITIONS: &[(&str, PositionCost)] = &[
    (
        "qwen3.8",
        PositionCost {
            normal: Some(29.5),
            kv8:    Some(16.4)
        }
    ),
    (
        "qwen27b",
        PositionCost {
            normal: Some(73.0),
            kv8:    None
        }
    ),
    (
        "qwen4-35b",
        PositionCost {
            normal: Some(24.7),
            kv8:    Some(14.1)
        }
    )
];

/// How severe one finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// The upstream refuses to start or the input is invalid.
    Error,
    /// The upstream warns; the start works and the behavior changes.
    Warning
}

/// One finding the check reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// How severe the finding is.
    pub level: Level,
    /// The sentence the CLI shows.
    pub text:  String
}

impl Finding {
    const fn new(level: Level, text: String) -> Self {
        Self {
            level,
            text
        }
    }

    /// An error the start would hit.
    #[must_use]
    pub fn error(text: impl Into<String>) -> Self {
        Self::new(Level::Error, text.into())
    }

    /// A warning the user should see.
    #[must_use]
    pub fn warning(text: impl Into<String>) -> Self {
        Self::new(Level::Warning, text.into())
    }
}

/// The budget the check computed, for the CLI to show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Budget {
    /// The resident weights of the big model.
    pub weights_gib:    f64,
    /// The KV pool at the configured positions.
    pub pool_gib:       Option<f64>,
    /// The working memory the prefill call takes.
    pub working_gib:    f64,
    /// The NPU models' memory, and how many names have no catalog size.
    pub npu_gib:        f64,
    /// The names without a catalog size.
    pub npu_unknown:    usize,
    /// The memory left for the OS and the file cache.
    pub host_left_gib:  f64,
    /// The memory the machine has.
    pub host_total_gib: f64
}

/// The answer the check gives.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The findings, in check order.
    pub findings: Vec<Finding>,
    /// The budget, when the big model is one the check knows.
    pub budget:   Option<Budget>
}

impl Report {
    /// Whether every finding is a warning.
    #[must_use]
    pub fn fits(&self) -> bool {
        !self
            .findings
            .iter()
            .any(|finding| finding.level == Level::Error)
    }

    /// The error findings.
    pub fn errors(&self) -> impl Iterator<Item = &Finding> {
        self.findings
            .iter()
            .filter(|finding| finding.level == Level::Error)
    }

    /// The warning findings.
    pub fn warnings(&self) -> impl Iterator<Item = &Finding> {
        self.findings
            .iter()
            .filter(|finding| finding.level == Level::Warning)
    }
}

/// The positions as a fraction, without the precision-loss cast.
pub(super) fn positions_f64(positions: u64) -> f64 {
    f64::from(u32::try_from(positions).unwrap_or(u32::MAX))
}

/// The position cost of one big model.
#[must_use]
pub fn position_cost(key: ModelKey) -> PositionCost {
    POSITIONS
        .iter()
        .find(|(name, _)| *name == key.as_str())
        .map_or_else(
            || PositionCost {
                normal: None,
                kv8:    None
            },
            |(_, cost)| *cost
        )
}

/// The resident weights of one big model, from its model page.
fn weights_gib(key: ModelKey) -> Option<f64> {
    info(key.as_str()).map(|entry| entry.gib)
}

/// The weights of an added model, in gibibytes of whole gigabytes on disk.
fn gibibytes_of(bytes: u64) -> f64 {
    f64::from(u32::try_from(gibibytes(bytes)).unwrap_or(u32::MAX))
}

/// Check one preset against a machine with `host_total_gib` of memory.
///
/// The model key names a registry model, an alias of one, or an added model;
/// the added model is checked against the size its catalog entry publishes,
/// with no position cost the upstream does not know.
#[must_use]
pub fn check(preset: &Preset, host_total_gib: f64) -> Report {
    let mut report = Report::default();
    if let Ok(key) = preset.model.key.parse::<ModelKey>() {
        check_npu(preset, &mut report);
        check_context(key, preset, &mut report);
        check_caps(preset, &mut report);
        if let Some(weights) = weights_gib(key) {
            check_budget(
                key.as_str(),
                weights,
                Some(position_cost(key)),
                preset,
                host_total_gib,
                &mut report
            );
        }
    } else {
        let Some(entry) = load().ok().and_then(|models| {
            models
                .into_iter()
                .find(|entry| entry.model.key == preset.model.key)
        }) else {
            report.findings.push(Finding::error(format!(
                "`{}` is not a model this machine serves; name a registry key or the key of an added model",
                preset.model.key
            )));
            return report;
        };
        check_npu(preset, &mut report);
        check_caps(preset, &mut report);
        check_budget(
            entry.model.key.as_str(),
            gibibytes_of(entry.model.total_bytes()),
            None,
            preset,
            host_total_gib,
            &mut report
        );
    }
    if let Some(dir) = &preset.cache_dir {
        warn_volatile_cache_dir(dir, filesystem_of(dir), &mut report);
    }
    report
}

/// The warning for a configuration change that orphans the disk cache.
///
/// The prompt cache keeps one subtree per configuration — the engine build,
/// the weights file, the context size, and every setting that changes the
/// saved bytes. A preset that moves `HALOGEN_CTX` or `HALOGEN_KV8` therefore
/// starts a fresh subtree: conversations re-read on the next start, and the
/// previous state stays on disk for a switch back.
///
/// # Arguments
///
/// * `preset` — the preset under check.
/// * `current_ctx` — the context the machine's settings name, when any.
/// * `current_kv8` — the KV8 switch the machine's settings name, when any.
/// * `cache_dir` — the disk cache the preset or the settings enable.
#[must_use]
pub fn cache_reset_hint(
    preset: &Preset,
    current_ctx: Option<u64>,
    current_kv8: Option<bool>,
    cache_dir: Option<&str>
) -> Option<String> {
    let cache_on = cache_dir.is_some_and(|dir| !dir.trim().is_empty());
    if !cache_on {
        return None;
    }
    let ctx_moves = preset
        .model
        .ctx
        .is_some_and(|ctx| current_ctx.is_none_or(|current| current != ctx));
    let kv8_moves = preset
        .model
        .kv8
        .is_some_and(|kv8| current_kv8.is_none_or(|current| current != kv8));
    (ctx_moves || kv8_moves).then(|| {
        "the context or the KV format changes: the disk cache of the previous configuration is not reused — conversations re-read on the next start, and the old state stays for a switch back".to_string()
    })
}

/// The filesystem type a path sits on, from the kernel's mount table.
fn filesystem_of(path: &str) -> Option<String> {
    let mounts = read_to_string("/proc/mounts").ok()?;
    let target = std::path::Path::new(path);
    mounts
        .lines()
        .filter_map(|line| {
            let columns: Vec<&str> = line.split_whitespace().collect();
            columns.get(1).map(|mount| (mount.to_string(), line))
        })
        .filter(|(mount, _)| target.starts_with(mount.as_str()))
        .max_by_key(|(mount, _)| mount.len())
        .and_then(|(_, line)| line.split_whitespace().nth(2).map(String::from))
}

/// The cache directory on a filesystem the upstream refuses.
///
/// The docs name the failure: a tmpfs or an overlay is refused and the cache
/// stays in RAM only, silently.
fn warn_volatile_cache_dir(dir: &str, filesystem: Option<String>, report: &mut Report) {
    const VOLATILE: [&str; 4] = ["tmpfs", "ramfs", "overlay", "devtmpfs"];
    if let Some(fstype) = filesystem
        && VOLATILE.contains(&fstype.as_str())
    {
        report.findings.push(Finding::warning(format!(
            "the prompt-cache directory {dir} sits on {fstype}: the upstream refuses direct I/O there and the cache stays in RAM only"
        )));
    }
}

/// The NPU set: the task rules and the memory the set takes.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::{ModelSection, Preset};

    fn preset(key: &str, ctx: Option<u64>) -> Preset {
        Preset {
            model:     ModelSection {
                key: key.to_string(),
                ctx,
                ..ModelSection::default()
            },
            npu:       crate::preset::NpuSection::default(),
            cache_dir: None
        }
    }

    #[test]
    fn an_unknown_model_key_is_an_error() {
        let report = check(
            &Preset {
                model: ModelSection {
                    key: "gpt-9".to_string(),
                    ..ModelSection::default()
                },
                ..Preset::default()
            },
            120.0
        );
        assert!(!report.fits());
        assert!(report.budget.is_none());
    }

    #[test]
    fn the_documented_defaults_fit_with_room() {
        let report = check(&preset("qwen4-35b", Some(262_144)), 120.0);
        assert!(report.fits(), "{:?}", report.findings);
        let budget = report.budget.unwrap_or_else(|| panic!("budget computed"));
        assert!((budget.host_left_gib - 57.85).abs() < 0.5);
    }

    #[test]
    fn a_context_past_the_native_needs_yarn_on_flash_next() {
        let report = check(&preset("qwen3.8", Some(1_048_576)), 120.0);
        assert!(!report.fits());
        let mut with_yarn = preset("qwen3.8", Some(1_048_576));
        with_yarn.model.rope_yarn = Some(4);
        with_yarn.model.kv_pool = Some(1_048_576);
        let report = check(&with_yarn, 200.0);
        assert!(report.fits(), "{:?}", report.findings);
        assert!(report.warnings().any(|finding| {
            finding
                .text
                .contains("YaRN is a different model configuration")
        }));
    }

    #[test]
    fn yarn_on_qwen4_is_a_warning_not_a_setting() {
        let mut p = preset("qwen4-35b", Some(262_144));
        p.model.rope_yarn = Some(4);
        let report = check(&p, 120.0);
        assert!(report.fits());
        assert!(
            report
                .warnings()
                .any(|finding| finding.text.contains("native context is 1M"))
        );
    }

    #[test]
    fn a_context_past_1m_is_refused_on_qwen4() {
        let report = check(&preset("qwen4-35b", Some(2_097_152)), 120.0);
        assert!(!report.fits());
    }

    #[test]
    fn an_oversized_max_tok_is_refused() {
        let mut p = preset("qwen4-35b", Some(262_144));
        p.model.max_tok = Some(65_536);
        let report = check(&p, 120.0);
        assert!(!report.fits());
    }

    #[test]
    fn two_asr_models_are_an_error() {
        let mut p = preset("qwen4-35b", Some(262_144));
        p.npu.models = vec!["qwen3-asr-0.6b".to_string(), "qwen3-asr-1.7b".to_string()];
        let report = check(&p, 120.0);
        assert!(!report.fits());
    }

    #[test]
    fn a_missing_dependency_warns() {
        let mut p = preset("qwen4-35b", Some(262_144));
        p.npu.models = vec!["qwen3-reranker-0.6b".to_string()];
        let report = check(&p, 120.0);
        assert!(report.fits());
        assert!(
            report
                .warnings()
                .any(|finding| finding.text.contains("qwen3-embedding-0.6b"))
        );
    }

    #[test]
    fn a_tight_budget_warns_about_the_host() {
        let mut p = preset("qwen4-35b", Some(1_048_576));
        p.model.kv_pool = Some(2_097_152);
        p.npu.models = vec!["flux2-klein-4b".to_string()];
        let report = check(&p, 64.0);
        assert!(
            report
                .errors()
                .any(|finding| finding.text.contains("more than the machine holds"))
        );
    }

    #[test]
    fn a_small_leftover_warns_about_the_file_cache() {
        let mut p = preset("qwen4-35b", Some(262_144));
        p.model.kv_pool = Some(1_048_576);
        p.npu.models = vec!["flux2-klein-4b".to_string(), "decider-4b".to_string()];
        let report = check(&p, 95.0);
        assert!(
            report
                .warnings()
                .any(|finding| finding.text.contains("left for everything else"))
        );
    }

    #[test]
    fn slots_past_the_pool_warn() {
        let mut p = preset("qwen4-35b", Some(262_144));
        p.model.kv_pool = Some(262_144);
        p.model.kv_slots = Some(8);
        let report = check(&p, 120.0);
        assert!(
            report
                .warnings()
                .any(|finding| finding.text.contains("the pool holds"))
        );
    }

    #[test]
    fn kv8_warns_and_halves_the_pool() {
        let mut p = preset("qwen4-35b", Some(524_288));
        p.model.kv8 = Some(true);
        p.model.kv_pool = Some(524_288);
        let report = check(&p, 120.0);
        let budget = report.budget.unwrap_or_else(|| panic!("budget"));
        assert!((budget.pool_gib.unwrap_or(0.0) - 7.05).abs() < 0.2);
        assert!(
            report
                .warnings()
                .any(|finding| finding.text.contains("NUMERIC"))
        );
    }

    #[test]
    fn an_indexer_budget_out_of_range_is_refused() {
        let mut p = preset("qwen4-35b", Some(262_144));
        p.model.indexer_budget = Some(16_384);
        let report = check(&p, 120.0);
        assert!(!report.fits());
    }

    #[test]
    fn a_context_change_with_a_disk_cache_warns() {
        let mut p = preset("qwen4-35b", Some(1_048_576));
        p.cache_dir = Some("/models/cache".to_string());
        let hint = cache_reset_hint(&p, Some(262_144), None, p.cache_dir.as_deref());
        assert!(hint.is_some_and(|text| text.contains("not reused")));
        assert!(
            cache_reset_hint(&p, Some(1_048_576), None, p.cache_dir.as_deref()).is_none(),
            "the same context keeps the subtree"
        );
        assert!(
            cache_reset_hint(&p, Some(262_144), None, None).is_none(),
            "without a disk cache there is nothing to orphan"
        );
    }

    #[test]
    fn a_cache_dir_on_a_volatile_filesystem_warns() {
        let mut report = Report::default();
        warn_volatile_cache_dir("/cache", Some("tmpfs".to_string()), &mut report);
        assert_eq!(report.findings.len(), 1);
        assert!(report.findings[0].text.contains("tmpfs"));
        let mut report = Report::default();
        warn_volatile_cache_dir("/cache", Some("ext4".to_string()), &mut report);
        assert_eq!(report.findings.len(), 0);
        let mut report = Report::default();
        warn_volatile_cache_dir("/cache", None, &mut report);
        assert_eq!(report.findings.len(), 0);
    }

    #[test]
    fn an_inkling_context_uses_its_own_limit() {
        let report = check(&preset("inkling", Some(1_048_576)), 120.0);
        assert!(report.fits(), "{:?}", report.findings);
        assert!(report.warnings().any(
            |finding| finding.text.contains("no published position cost")
                || finding.text.contains("sizes the pool itself")
        ));
    }
}
