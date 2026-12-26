// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The metrics journal: what the server did, over time.
//!
//! Every status build appends one sample — the speeds, the queue, the KV
//! fill, the engine version that served it, and the busy share of the GPU.
//! The journal answers the question a live value cannot: is the machine
//! slower today than it was, and does a drop read as the version or as the
//! GPU taken by another client. The samples older than a week are pruned
//! on write.

use std::{fs::read_to_string, path::Path};

use serde::{Deserialize, Serialize};

use super::status::output::StatusOutput;
use crate::{
    error::AppResult, paths::write_private_atomic, server::paths::metrics_file, system::sensors,
    time::now_secs
};

/// The samples the journal keeps, in seconds.
const RETENTION_SECS: u64 = 7 * 24 * 60 * 60;

/// One sampled moment of the server.
///
/// The fields default on read: a journal line written before a field existed
/// still parses.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sample {
    /// The moment of the sample, in seconds since the Unix epoch.
    pub ts:               u64,
    /// The decode speed the engine reported, in tokens per second.
    pub decode_tok_s:     Option<f64>,
    /// The prefill speed the engine reported, in tokens per second.
    pub prompt_tok_s:     Option<f64>,
    /// The conversations generating at the moment.
    pub in_flight:        Option<u32>,
    /// The requests waiting for a slot.
    pub queued:           Option<u32>,
    /// The KV positions in use.
    pub kv_used:          Option<u64>,
    /// The KV positions the pool holds.
    pub kv_total:         Option<u64>,
    /// The version of the engine that served the sample.
    #[serde(default)]
    pub engine_version:   Option<String>,
    /// The share of the GPU busy at the sample, in percent: a high figure
    /// beside a low speed reads as the GPU belonging to another client.
    #[serde(default)]
    pub gpu_busy_percent: Option<u32>
}

/// Record a sample of the status into the journal.
///
/// A status without a decode speed (the server is down) is not recorded:
/// the journal is about serving. A write that fails warns and skips the
/// sample: telemetry never fails the status it measures.
pub fn record(output: &StatusOutput) {
    if let Err(error) = record_at(&metrics_file(), output, now_secs()) {
        tracing::warn!("the metrics journal could not record the sample: {error}");
    }
}

/// The trend of the decode speed against the older samples, when there are
/// enough to compare with.
#[must_use]
pub fn trend(output: &StatusOutput) -> Option<String> {
    trend_at(&metrics_file(), output, now_secs())
}

/// Append one sample and prune the journal.
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub fn record_at(path: &Path, output: &StatusOutput, now: u64) -> AppResult<()> {
    record_at_with_busy(path, output, now, sensors::machine().busy_percent)
}

/// Append one sample with the given GPU busy share, so the write is testable
/// without reading the host's sensors.
fn record_at_with_busy(
    path: &Path,
    output: &StatusOutput,
    now: u64,
    busy_percent: Option<u32>
) -> AppResult<()> {
    if output.metrics.decode_tok_s.is_none() {
        return Ok(());
    }
    let sample = Sample {
        ts:               now,
        decode_tok_s:     output.metrics.decode_tok_s,
        prompt_tok_s:     output.metrics.prompt_tok_s,
        in_flight:        output.in_flight,
        queued:           output.queued,
        kv_used:          output.metrics.kv_used_positions,
        kv_total:         output.kv_pool_positions,
        engine_version:   output.version.clone(),
        gpu_busy_percent: busy_percent
    };
    let mut kept: Vec<Sample> = read_samples(path)
        .into_iter()
        .filter(|old| now.saturating_sub(old.ts) <= RETENTION_SECS)
        .collect();
    kept.push(sample);
    let mut body = String::new();
    for old in &kept {
        body.push_str(&serde_json::to_string(old)?);
        body.push('\n');
    }
    write_private_atomic(path, &body)
}

/// The trend sentence: the current decode speed against the typical of the
/// previous days. `None` when either side is missing.
#[must_use]
pub fn trend_at(path: &Path, output: &StatusOutput, now: u64) -> Option<String> {
    let current = output.metrics.decode_tok_s?;
    let past: Vec<f64> = read_samples(path)
        .into_iter()
        .filter(|sample| {
            let age = now.saturating_sub(sample.ts);
            age >= 24 * 60 * 60
        })
        .filter_map(|sample| sample.decode_tok_s)
        .collect();
    if past.is_empty() {
        return None;
    }
    let mut sorted = past;
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let baseline = sorted[sorted.len() / 2];
    if baseline <= 0.0 {
        return None;
    }
    let ratio = current / baseline;
    let direction = if ratio >= 1.1 {
        "above"
    } else if ratio <= 0.9 {
        "below"
    } else {
        "on par with"
    };
    Some(format!(
        "decode {direction} the previous days' pace ({current:.1} vs {baseline:.1} tok/s)"
    ))
}

/// The samples in the file.
fn read_samples(path: &Path) -> Vec<Sample> {
    let Ok(content) = read_to_string(path) else {
        return Vec::new();
    };
    content
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::*;
    use crate::server::status::query::MetricsResponse;

    /// A journal of its own, in a directory that goes away with the test.
    fn journal_path(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::Builder::new()
            .prefix(&format!("xenon-metrics-{tag}-"))
            .tempdir()
            .expect("journal dir");
        let path = dir.path().join("metrics.jsonl");
        (dir, path)
    }

    fn output_with(decode: f64) -> StatusOutput {
        StatusOutput {
            metrics: MetricsResponse {
                decode_tok_s: Some(decode),
                ..MetricsResponse::default()
            },
            ..StatusOutput::default()
        }
    }

    #[test]
    fn the_journal_records_the_kv_pool_not_a_slot_context() {
        let (_dir, path) = journal_path("kv");
        let mut output = output_with(100.0);
        output.context_used_positions = Some(4000);
        output.metrics.kv_used_positions = Some(246_272);
        output.kv_pool_positions = Some(262_144);
        record_at_with_busy(&path, &output, 10_000, Some(42)).expect("the sample is written");
        let samples = read_samples(&path);
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].kv_used, Some(246_272));
        assert_eq!(samples[0].kv_total, Some(262_144));
    }

    #[test]
    fn a_status_without_decode_is_not_recorded() {
        let (_dir, path) = journal_path("empty");
        let output = StatusOutput {
            metrics: MetricsResponse {
                decode_tok_s: None,
                ..MetricsResponse::default()
            },
            ..StatusOutput::default()
        };
        record_at_with_busy(&path, &output, 1_000, Some(42)).expect("record");
        assert!(!path.exists(), "nothing to journal");
    }

    #[test]
    fn the_journal_prunes_past_the_week() {
        let (_dir, path) = journal_path("prune");
        let output = output_with(100.0);
        record_at_with_busy(&path, &output, 1, Some(42)).expect("record");
        record_at_with_busy(&path, &output, 8 * 24 * 60 * 60, Some(42)).expect("record");
        let samples = read_samples(&path);
        assert_eq!(samples.len(), 1, "the week-old sample is pruned");
    }

    #[test]
    fn the_trend_reads_yesterday_only() {
        let day = 24 * 60 * 60;
        let now = 10 * day;
        let (_par, path) = journal_path("par");
        record_at_with_busy(&path, &output_with(100.0), now - 2 * day, Some(42))
            .expect("baseline");
        record_at_with_busy(&path, &output_with(100.0), now - 3600, Some(42)).expect("today");
        let trend = trend_at(&path, &output_with(100.0), now);
        assert!(trend.is_some_and(|text| text.contains("on par with")));
        let (_above, path) = journal_path("above");
        record_at_with_busy(&path, &output_with(100.0), now - 2 * day, Some(42))
            .expect("baseline");
        let trend = trend_at(&path, &output_with(150.0), now);
        assert!(trend.is_some_and(|text| text.contains("above")));
        let (_below, path) = journal_path("below");
        record_at_with_busy(&path, &output_with(100.0), now - 2 * day, Some(42))
            .expect("baseline");
        let trend = trend_at(&path, &output_with(50.0), now);
        assert!(trend.is_some_and(|text| text.contains("below")));
    }

    #[test]
    fn no_history_no_trend() {
        let (_dir, path) = journal_path("none");
        let output = output_with(100.0);
        assert!(trend_at(&path, &output, 100).is_none());
    }

    #[test]
    fn a_sample_line_names_the_engine_and_the_gpu() {
        let (_dir, path) = journal_path("engine");
        let mut output = output_with(100.0);
        output.version = Some("0.23.12".to_string());
        record_at_with_busy(&path, &output, 1_000, Some(42)).expect("record");
        let line = read_to_string(&path).expect("the journal line");
        assert!(
            line.contains("\"engine_version\":\"0.23.12\""),
            "line: {line}"
        );
        assert!(
            line.contains("\"gpu_busy_percent\":42"),
            "the line names the busy share: {line}"
        );
    }

    #[test]
    fn an_old_line_without_the_new_fields_still_parses() {
        let (_dir, path) = journal_path("old");
        let line = r#"{"ts":10,"decode_tok_s":90.0,"prompt_tok_s":null,"in_flight":null,"queued":null,"kv_used":null,"kv_total":null}"#;
        write(&path, format!("{line}\n")).expect("the old line");
        let samples = read_samples(&path);
        assert_eq!(samples.len(), 1, "the old line parses");
        assert_eq!(samples[0].engine_version, None);
        assert_eq!(samples[0].gpu_busy_percent, None);
        assert_eq!(samples[0].decode_tok_s, Some(90.0));
    }
}
