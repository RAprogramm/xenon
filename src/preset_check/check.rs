// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What the report checks: the weights the preset needs, the cache it would
//! reset, and the file system it writes to.

use std::fs::read_to_string;

use super::{
    position_cost::position_cost,
    report::{Finding, Report, warn_volatile_cache_dir},
    thresholds::{check_budget, check_caps, check_context, check_npu}
};
use crate::{
    model_catalog::info,
    preset::Preset,
    registry::{gibibytes, local::load, models::ModelKey}
};

/// The host memory the server leaves for the OS and the file cache.
pub const HOST_RESERVE_GIB: f64 = 20.0;

/// The positions as a fraction, without the precision-loss cast.
#[must_use]
pub fn positions_f64(positions: u64) -> f64 {
    f64::from(u32::try_from(positions).unwrap_or(u32::MAX))
}

/// The resident weights of one big model, from its model page.
pub fn weights_gib(key: ModelKey) -> Option<f64> {
    info(key.as_str()).map(|entry| entry.gib)
}

/// The weights of an added model, in gibibytes of whole gigabytes on disk.
pub fn gibibytes_of(bytes: u64) -> f64 {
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
pub fn filesystem_of(path: &str) -> Option<String> {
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
