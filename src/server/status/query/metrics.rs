// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What the engine counts: the request rates, the draft hits, and the KV pool
//! work, read from the metrics endpoint as text.

use std::collections::HashMap;

use reqwest::Client;

use crate::{error::AppResult, http::get};

#[derive(Debug, Clone, Default)]
pub struct MetricsResponse {
    pub decode_tok_s:            Option<f64>,
    pub prompt_tok_s:            Option<f64>,
    pub prompt_tokens_total:     Option<f64>,
    pub generated_tokens_total:  Option<f64>,
    pub decode_seconds_total:    Option<f64>,
    pub prompt_seconds_total:    Option<f64>,
    pub requests_total:          Option<u64>,
    pub busy_for_s:              Option<f64>,
    pub draft_tokens_total:      Option<f64>,
    pub draft_accepted_total:    Option<f64>,
    pub compact_total:           Option<u64>,
    pub kv_used_positions:       Option<u64>,
    /// Whether the server saves its cache into the folder on disk, as
    /// `halogen:cache_disk_enabled` states it.
    pub cache_disk_enabled:      Option<bool>,
    /// The bytes the cache folder holds, `halogen:cache_disk_bytes`.
    pub cache_disk_bytes:        Option<u64>,
    /// The bytes the cache folder may hold, `halogen:cache_disk_budget_bytes`.
    pub cache_disk_budget_bytes: Option<u64>,
    /// The requests the folder served instead of a re-read,
    /// `halogen:cache_disk_hits_total`.
    pub cache_disk_hits_total:   Option<u64>
}

/// The KV pool counters that count compaction events: a move, a pack, a
/// grow, or a relocation of positions inside the pool.
const COMPACT_COUNTERS: [&str; 4] = [
    "halogen:kv_pool_moves_total",
    "halogen:kv_pool_packs_total",
    "halogen:kv_pool_grows_total",
    "halogen:kv_pool_relocations_total"
];

pub async fn query_metrics(
    client: &Client,
    port: u16,
    api_key: &str
) -> AppResult<MetricsResponse> {
    let url = format!("http://127.0.0.1:{port}/metrics");
    let response = get(client, &url, api_key).await?;
    if !response.status().is_success() {
        return Ok(MetricsResponse::default());
    }
    let text = response.text().await?;
    Ok(parse_metrics_text(&text))
}

fn parse_metrics_text(text: &str) -> MetricsResponse {
    let mut metrics = HashMap::new();
    for line in text.lines() {
        if line.starts_with("llamacpp:") || line.starts_with("halogen:") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                metrics.insert(parts[0].to_string(), parts[1].to_string());
            }
        }
    }
    let gt = metrics
        .get("llamacpp:tokens_predicted_total")
        .and_then(|s| s.parse::<f64>().ok());
    let gs = metrics
        .get("llamacpp:tokens_predicted_seconds_total")
        .and_then(|s| s.parse::<f64>().ok());
    let pt = metrics
        .get("llamacpp:prompt_tokens_total")
        .and_then(|s| s.parse::<f64>().ok());
    let ps = metrics
        .get("llamacpp:prompt_seconds_total")
        .and_then(|s| s.parse::<f64>().ok());
    let kv_used = metrics
        .get("llamacpp:kv_cache_tokens")
        .and_then(|s| s.parse().ok());
    let cache_disk_enabled = metrics
        .get("halogen:cache_disk_enabled")
        .and_then(|s| s.parse::<u64>().ok())
        .map(|value| value != 0);
    let cache_disk_bytes = metrics
        .get("halogen:cache_disk_bytes")
        .and_then(|s| s.parse().ok());
    let cache_disk_budget = metrics
        .get("halogen:cache_disk_budget_bytes")
        .and_then(|s| s.parse().ok());
    let cache_disk_hits = metrics
        .get("halogen:cache_disk_hits_total")
        .and_then(|s| s.parse().ok());
    let requests = metrics
        .get("halogen:requests_total")
        .and_then(|s| s.parse().ok());
    let busy_for = metrics
        .get("halogen:busy_for_seconds")
        .and_then(|s| s.parse().ok());
    let draft_total = metrics
        .get("halogen:draft_tokens_total")
        .and_then(|s| s.parse().ok());
    let draft_accepted = metrics
        .get("halogen:draft_tokens_accepted_total")
        .and_then(|s| s.parse().ok());
    let mut found = false;
    let mut compact = 0u64;
    for key in COMPACT_COUNTERS {
        if let Some(value) = metrics.get(key).and_then(|s| s.parse::<u64>().ok()) {
            found = true;
            compact += value;
        }
    }
    MetricsResponse {
        decode_tok_s: gt
            .zip(gs)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        prompt_tok_s: pt
            .zip(ps)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        decode_seconds_total: gs,
        prompt_seconds_total: ps,
        prompt_tokens_total: pt,
        generated_tokens_total: gt,
        requests_total: requests,
        busy_for_s: busy_for,
        draft_tokens_total: draft_total,
        draft_accepted_total: draft_accepted,
        compact_total: found.then_some(compact),
        kv_used_positions: kv_used,
        cache_disk_enabled,
        cache_disk_bytes,
        cache_disk_budget_bytes: cache_disk_budget,
        cache_disk_hits_total: cache_disk_hits
    }
}

#[cfg(test)]
mod tests {
    use super::parse_metrics_text;

    #[test]
    fn parse_metrics_text_handles_empty_and_broken_lines() {
        let parsed = parse_metrics_text("");
        assert!(parsed.decode_tok_s.is_none());
        assert!(parsed.kv_used_positions.is_none());
        let parsed = parse_metrics_text(
            "garbage
llamacpp:kv_cache_tokens not-a-number
halogen:requests_total 7
"
        );
        assert_eq!(parsed.requests_total, Some(7));
        assert!(parsed.kv_used_positions.is_none());
    }

    #[test]
    fn parse_metrics_text_reads_the_disk_cache_tier() {
        let parsed = parse_metrics_text(
            "halogen:cache_disk_enabled 1
halogen:cache_disk_bytes 34359738368
halogen:cache_disk_budget_bytes 68719476736
halogen:cache_disk_hits_total 12
"
        );
        assert_eq!(parsed.cache_disk_enabled, Some(true));
        assert_eq!(parsed.cache_disk_bytes, Some(34_359_738_368));
        assert_eq!(parsed.cache_disk_budget_bytes, Some(68_719_476_736));
        assert_eq!(parsed.cache_disk_hits_total, Some(12));
    }

    #[test]
    fn a_disk_tier_answer_without_the_counters_names_nothing() {
        let parsed = parse_metrics_text("halogen:cache_disk_enabled 0\n");
        assert_eq!(parsed.cache_disk_enabled, Some(false));
        assert_eq!(parsed.cache_disk_bytes, None);
        assert_eq!(parsed.cache_disk_budget_bytes, None);
        assert_eq!(parsed.cache_disk_hits_total, None);
        let parsed = parse_metrics_text("");
        assert_eq!(parsed.cache_disk_enabled, None);
    }

    #[test]
    fn parse_metrics_text_ignores_zero_seconds_and_nan() {
        let parsed = parse_metrics_text(
            "llamacpp:tokens_predicted_total 10
llamacpp:tokens_predicted_seconds_total 0
llamacpp:prompt_tokens_total 5
llamacpp:prompt_seconds_total NaN
"
        );
        assert!(parsed.decode_tok_s.is_none());
        assert!(parsed.prompt_tok_s.is_none());
    }
}
