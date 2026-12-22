// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The checks a profile has to pass before the next start uses it.
//!
//! Every threshold here is a documented one: the position cost and the
//! resident weights per model come from the upstream model pages, the
//! working memory from the configuration page, the caps and the
//! answer-changing opt-ins from FLAGS.md. The check is arithmetic, not
//! policy: it says what the upstream refuses and what the upstream warns
//! about, and leaves taste to the user.

use std::fs::read_to_string;

use crate::{
    model_catalog::{Rule, info, memory_gib, rule_violations},
    profile::Profile,
    registry::models::ModelKey
};

/// The host memory the server leaves for the OS and the file cache.
const HOST_RESERVE_GIB: f64 = 20.0;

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
fn positions_f64(positions: u64) -> f64 {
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

/// Check one profile against a machine with `host_total_gib` of memory.
///
/// The model key names a registry model, an alias of one, or an added model;
/// the added model is checked against the size its catalog entry publishes,
/// with no position cost the upstream does not know.
#[must_use]
pub fn check(profile: &Profile, host_total_gib: f64) -> Report {
    let mut report = Report::default();
    match profile.model.key.parse::<ModelKey>() {
        Ok(key) => {
            check_npu(profile, &mut report);
            check_context(key, profile, &mut report);
            check_caps(profile, &mut report);
            if let Some(weights) = weights_gib(key) {
                check_budget(
                    key.as_str(),
                    weights,
                    Some(position_cost(key)),
                    profile,
                    host_total_gib,
                    &mut report
                );
            }
        }
        Err(_) => {
            let Some(entry) = crate::registry::local::load()
                .ok()
                .and_then(|models| {
                    models
                        .into_iter()
                        .find(|entry| entry.model.key == profile.model.key)
                })
            else {
                report.findings.push(Finding::error(format!(
                    "`{}` is not a model this machine serves; name a registry key or the key of an added model",
                    profile.model.key
                )));
                return report;
            };
            check_npu(profile, &mut report);
            check_caps(profile, &mut report);
            check_budget(
                entry.model.key.as_str(),
                crate::registry::gibibytes(entry.model.total_bytes()) as f64,
                None,
                profile,
                host_total_gib,
                &mut report
            );
        }
    }
    if let Some(dir) = &profile.cache_dir {
        warn_volatile_cache_dir(dir, filesystem_of(dir), &mut report);
    }
    report
}

/// The warning for a configuration change that orphans the disk cache.
///
/// The prompt cache keeps one subtree per configuration — the engine build,
/// the weights file, the context size, and every setting that changes the
/// saved bytes. A profile that moves `HALOGEN_CTX` or `HALOGEN_KV8` therefore
/// starts a fresh subtree: conversations re-read on the next start, and the
/// previous state stays on disk for a switch back.
///
/// # Arguments
///
/// * `profile` — the profile under check.
/// * `current_ctx` — the context the machine's settings name, when any.
/// * `current_kv8` — the KV8 switch the machine's settings name, when any.
/// * `cache_dir` — the disk cache the profile or the settings enable.
#[must_use]
pub fn cache_reset_hint(
    profile: &Profile,
    current_ctx: Option<u64>,
    current_kv8: Option<bool>,
    cache_dir: Option<&str>
) -> Option<String> {
    let cache_on = cache_dir.is_some_and(|dir| !dir.trim().is_empty());
    if !cache_on {
        return None;
    }
    let ctx_moves = profile
        .model
        .ctx
        .is_some_and(|ctx| current_ctx.is_none_or(|current| current != ctx));
    let kv8_moves = profile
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
fn check_npu(profile: &Profile, report: &mut Report) {
    if profile.npu.models.is_empty() {
        return;
    }
    for violation in rule_violations(&profile.npu.models) {
        match violation {
            Rule::Unknown(name) => report.findings.push(Finding::error(format!(
                "`{name}` is not a model the upstream serves; name a catalog model or a path under /models"
            ))),
            Rule::Duplicate(name) => {
                report
                    .findings
                    .push(Finding::error(format!("`{name}` is named twice")));
            }
            Rule::TwoSpeechToText => report.findings.push(Finding::error(
                "two speech-to-text models: the upstream serves one at a time — name one ASR size"
            )),
            Rule::TwoTextToSpeech => report.findings.push(Finding::error(
                "two text-to-speech models: the upstream serves one at a time — name one TTS size"
            )),
            Rule::MissingDependency { model, requires } => report.findings.push(Finding::warning(
                format!("`{model}` runs on `{requires}`'s device files; name `{requires}` too, or the pairing may not start")
            ))
        }
    }
    let (total, unknown) = memory_gib(&profile.npu.models);
    if unknown > 0 {
        report.findings.push(Finding::warning(format!(
            "{unknown} named model(s) have no catalog size; the budget below is a floor"
        )));
    }
    if total > 0.0 {
        report.findings.push(Finding::warning(format!(
            "the NPU set takes about {total:.1} GiB of unswappable host memory; the Flash model runs somewhat slower while the NPU works"
        )));
    }
}

/// The context rules: the native limits and the `YaRN` opt-in.
fn check_context(key: ModelKey, profile: &Profile, report: &mut Report) {
    let Some(ctx) = profile.model.ctx else {
        return;
    };
    let yarn = profile.model.rope_yarn.unwrap_or(0);
    match key {
        ModelKey::Qwen | ModelKey::Qwen27B => {
            if ctx > 262_144 {
                if yarn == 0 {
                    report.findings.push(Finding::error(format!(
                        "a context of {ctx} on {} refuses to start without `HALOGEN_ROPE_YARN`; the native context is 262,144",
                        key.as_str()
                    )));
                } else {
                    if ctx > 262_144_u64.saturating_mul(u64::from(yarn)) {
                        report.findings.push(Finding::error(format!(
                            "a context of {ctx} passes what YaRN factor {yarn} serves (262,144 × {yarn})"
                        )));
                    }
                    report.findings.push(Finding::warning(
                        "YaRN is a different model configuration, not a cache setting: quality costs about 0.4-0.6% of perplexity and speculative decode about 10%, on short prompts included"
                    ));
                    if profile.model.max_tok.is_some_and(|tok| tok > 16_384) {
                        report.findings.push(Finding::warning(
                            "past the native context the server caps HALOGEN_MAX_TOK at 16,384 and prints it"
                        ));
                    }
                }
            } else if yarn > 0 {
                report.findings.push(Finding::warning(
                    "YaRN rescales every position's RoPE, short prompts included; the upstream advises it only when the context needs it"
                ));
            }
            if yarn != 0 && yarn != 2 && yarn != 4 {
                report.findings.push(Finding::warning(format!(
                    "YaRN factor {yarn} is not one the upstream documents (2 for 524,288, 4 for 1,048,576)"
                )));
            }
        }
        ModelKey::Qwen4_35B => {
            if ctx > 1_048_576 {
                report.findings.push(Finding::error(format!(
                    "a context of {ctx} passes the native 1,048,576 of qwen4-35b; YaRN does not apply to this model"
                )));
            }
            if yarn > 0 {
                report.findings.push(Finding::warning(
                    "qwen4-35b's native context is 1M: YaRN rescales positions for nothing here"
                ));
            }
        }
        ModelKey::Inkling => {
            if ctx > 1_048_576 {
                report.findings.push(Finding::error(format!(
                    "a context of {ctx} passes the native 1,048,576 of inkling"
                )));
            }
        }
        ModelKey::Flint => {
            if ctx > 1_048_576 {
                report.findings.push(Finding::warning(format!(
                    "a context of {ctx} has no published limit for flint; the server sizes what the machine holds"
                )));
            }
        }
    }
}

/// The caps the upstream enforces.
fn check_caps(profile: &Profile, report: &mut Report) {
    if profile.model.max_tok.is_some_and(|tok| tok > 32_768) {
        report.findings.push(Finding::error(
            "HALOGEN_MAX_TOK past 32,768 does not fit: it sizes the prefill arena, and the server refuses to start"
        ));
    }
    if profile.model.kv_slots.is_some_and(|slots| slots > 64) {
        report.findings.push(Finding::error(
            "HALOGEN_KV_SLOTS is capped at 64 by the upstream"
        ));
    }
    if let Some(budget) = profile.model.indexer_budget {
        if !(2_048..=8_192).contains(&budget) {
            report.findings.push(Finding::error(format!(
                "HALOGEN_INDEXER_BUDGET takes 2,048 to 8,192; {budget} is refused"
            )));
        } else if budget > 2_048 {
            report.findings.push(Finding::warning(
                "an indexer budget above 2,048 attends more tokens than the checkpoint was trained on: long-prompt answers are not byte-identical"
            ));
        }
    }
    if profile.model.kv8 == Some(true) {
        report.findings.push(Finding::warning(
            "the 8-bit KV cache is NUMERIC: answers sit close to, not byte-identical with, the 16-bit cache's, and disk prompt-cache files belong to one format"
        ));
    }
}

/// The memory budget: weights, pool, working memory, NPU, reserve.
fn check_budget(
    name: &str,
    weights: f64,
    cost: Option<PositionCost>,
    profile: &Profile,
    host_total_gib: f64,
    report: &mut Report
) {
    let ctx = profile.model.ctx.unwrap_or(262_144);
    let positions = profile.model.kv_pool.unwrap_or(2 * ctx);
    let kv8 = profile.model.kv8 == Some(true);
    let chosen = cost.and_then(|cost| if kv8 { cost.kv8.or(cost.normal) } else { cost.normal });
    let pool = chosen.map(|kib| positions_f64(positions) * kib / (1024.0 * 1024.0));
    if kv8 && cost.as_ref().is_some_and(|cost| cost.kv8.is_none() && cost.normal.is_some()) {
        report.findings.push(Finding::warning(format!(
            "no published position cost with KV8 for {name}; the budget uses the 16-bit number"
        )));
    }
    if pool.is_none() {
        report.findings.push(Finding::warning(format!(
            "{name} publishes no position cost; the server sizes the pool itself — verify the actual pool after the start"
        )));
    }
    let max_tok = profile.model.max_tok.unwrap_or(32_768);
    let working = 12.6 * f64::from(max_tok) / 32_768.0;
    let (npu, unknown) = memory_gib(&profile.npu.models);
    let host_left =
        host_total_gib - weights - pool.unwrap_or(0.0) - working - npu - HOST_RESERVE_GIB;
    if host_left < 0.0 {
        report.findings.push(Finding::error(format!(
            "the profile needs more than the machine holds: {weights:.1} GiB of weights + {pool:.1} pool + {working:.1} working + {npu:.1} NPU + {HOST_RESERVE_GIB} reserve against {host_total_gib:.1} GiB",
            pool = pool.unwrap_or(0.0)
        )));
    } else if host_left < 10.0 {
        report.findings.push(Finding::warning(format!(
            "only {host_left:.1} GiB left for everything else: past about 10 GiB the lookup table pages in from disk on every long prompt; the desktop's share comes out of the same number"
        )));
    }
    let per_session = ctx + 8_192;
    if let Some(slots) = profile.model.kv_slots {
        let needed = f64::from(slots) * positions_f64(per_session);
        if needed > positions_f64(positions) {
            report.findings.push(Finding::warning(format!(
                "{slots} slots of a full ctx plus the answer budget need {needed:.0} positions; the pool holds {positions}"
            )));
        }
    }
    report.budget = Some(Budget {
        weights_gib: weights,
        pool_gib: pool,
        working_gib: working,
        npu_gib: npu,
        npu_unknown: unknown,
        host_left_gib: host_left,
        host_total_gib
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{ModelSection, Profile};

    fn profile(key: &str, ctx: Option<u64>) -> Profile {
        Profile {
            model:     ModelSection {
                key: key.to_string(),
                ctx,
                ..ModelSection::default()
            },
            npu:       crate::profile::NpuSection::default(),
            cache_dir: None
        }
    }

    #[test]
    fn an_unknown_model_key_is_an_error() {
        let report = check(
            &Profile {
                model: ModelSection {
                    key: "gpt-9".to_string(),
                    ..ModelSection::default()
                },
                ..Profile::default()
            },
            120.0
        );
        assert!(!report.fits());
        assert!(report.budget.is_none());
    }

    #[test]
    fn the_documented_defaults_fit_with_room() {
        let report = check(&profile("qwen4-35b", Some(262_144)), 120.0);
        assert!(report.fits(), "{:?}", report.findings);
        let budget = report.budget.unwrap_or_else(|| panic!("budget computed"));
        assert!((budget.host_left_gib - 57.85).abs() < 0.5);
    }

    #[test]
    fn a_context_past_the_native_needs_yarn_on_flash_next() {
        let report = check(&profile("qwen3.8", Some(1_048_576)), 120.0);
        assert!(!report.fits());
        let mut with_yarn = profile("qwen3.8", Some(1_048_576));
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
        let mut p = profile("qwen4-35b", Some(262_144));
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
        let report = check(&profile("qwen4-35b", Some(2_097_152)), 120.0);
        assert!(!report.fits());
    }

    #[test]
    fn an_oversized_max_tok_is_refused() {
        let mut p = profile("qwen4-35b", Some(262_144));
        p.model.max_tok = Some(65_536);
        let report = check(&p, 120.0);
        assert!(!report.fits());
    }

    #[test]
    fn two_asr_models_are_an_error() {
        let mut p = profile("qwen4-35b", Some(262_144));
        p.npu.models = vec!["qwen3-asr-0.6b".to_string(), "qwen3-asr-1.7b".to_string()];
        let report = check(&p, 120.0);
        assert!(!report.fits());
    }

    #[test]
    fn a_missing_dependency_warns() {
        let mut p = profile("qwen4-35b", Some(262_144));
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
        let mut p = profile("qwen4-35b", Some(1_048_576));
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
        let mut p = profile("qwen4-35b", Some(262_144));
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
        let mut p = profile("qwen4-35b", Some(262_144));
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
        let mut p = profile("qwen4-35b", Some(524_288));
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
        let mut p = profile("qwen4-35b", Some(262_144));
        p.model.indexer_budget = Some(16_384);
        let report = check(&p, 120.0);
        assert!(!report.fits());
    }

    #[test]
    fn a_context_change_with_a_disk_cache_warns() {
        let mut p = profile("qwen4-35b", Some(1_048_576));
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
        let report = check(&profile("inkling", Some(1_048_576)), 120.0);
        assert!(report.fits(), "{:?}", report.findings);
        assert!(report.warnings().any(
            |finding| finding.text.contains("no published position cost")
                || finding.text.contains("sizes the pool itself")
        ));
    }
}
