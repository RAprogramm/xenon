// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The NPU set and the memory budget: what the machine holds against the
//! weights, the pool, the working memory, the NPU models, and the reserve.

use super::{Facts, Finding, POOL_SIZING_PHRASE};
use crate::{
    config::Config,
    model_catalog::{Rule, memory_gib, rule_violations}
};

/// The host memory the server leaves for the OS and the file cache when the
/// settings name no reserve of their own.
const HOST_RESERVE_GIB: u64 = 20;

/// The prefill scratch the working memory takes at the default prefill call,
/// in GiB, per the upstream's own measurement.
const WORKING_GIB: f64 = 12.6;

/// The default prefill call the working memory scales from.
const DEFAULT_MAX_TOK: u32 = 32_768;

/// The pool the engine defaults to: twice the context of one request.
const POOL_PER_CTX: u64 = 2;

/// The answer headroom one conversation keeps beside its context.
const ANSWER_ROOM: u64 = 8_192;

/// The memory left for everything else before the lookup table pages in from
/// disk on every long prompt, in GiB.
const COMFORT_GIB: f64 = 10.0;

/// The cost of one KV position, per cache format, in KiB.
///
/// `None` means the upstream publishes no constant and the server sizes the
/// pool itself; the caller resolves it from the model's artifacts.
#[derive(Debug, Clone, Copy)]
pub struct PositionCost {
    /// The 16-bit cache's cost per position, in KiB.
    pub normal: Option<f64>,
    /// The 8-bit cache's cost per position, in KiB.
    pub kv8:    Option<f64>
}

/// The NPU rules: the names the upstream refuses and the memory the set takes
/// from the host.
pub(super) fn check_npu(config: &Config, findings: &mut Vec<Finding>) {
    let names = npu_names(config);
    if names.is_empty() {
        return;
    }
    for violation in rule_violations(&names) {
        match violation {
            Rule::Unknown(name) => findings.push(Finding::error(format!(
                "`{name}` is not a model the upstream serves; name a catalog model or a path under /models"
            ))),
            Rule::Duplicate(name) => {
                findings
                    .push(Finding::error(format!("`{name}` is named twice")));
            }
            Rule::TwoSpeechToText => findings.push(Finding::error(
                "two speech-to-text models: the upstream serves one at a time — name one ASR size"
            )),
            Rule::TwoTextToSpeech => findings.push(Finding::error(
                "two text-to-speech models: the upstream serves one at a time — name one TTS size"
            )),
            Rule::MissingDependency { model, requires } => findings.push(Finding::warning(
                format!("`{model}` runs on `{requires}`'s device files; name `{requires}` too, or the pairing may not start")
            )),
        }
    }
    let (total, unknown) = memory_gib(&names);
    if unknown > 0 {
        findings.push(Finding::warning(format!(
            "{unknown} named model(s) have no catalog size; the budget below is a floor"
        )));
    }
    if total > 0.0 {
        findings.push(Finding::warning(format!(
            "the NPU set takes about {total:.1} GiB of unswappable host memory; the Flash model runs somewhat slower while the NPU works"
        )));
    }
}

/// The memory budget: the weights, the pool, the working memory, the NPU set,
/// and the reserve against what the machine holds.
///
/// The pool comes from `HALOGEN_KV_POOL_POSITIONS` — the attention positions
/// resident across all conversations — or from the engine's default of twice
/// the context, when an artifact names it. The settings that fit are the ones
/// whose sum stays under the machine's memory with the reserve left over.
pub(super) fn check_budget(config: &Config, facts: &Facts, findings: &mut Vec<Finding>) {
    let Some(weights) = facts.weights_gib else {
        return;
    };
    let kv8 = config.halogen_kv8 == Some(true);
    let ctx = config.halogen_ctx.or(facts.native_context);
    let positions = config
        .halogen_kv_pool_positions
        .or_else(|| ctx.map(|ctx| ctx.saturating_mul(POOL_PER_CTX)));
    let chosen = chosen_cost(facts.position_cost, kv8);
    let pool = positions
        .zip(chosen)
        .map(|(positions, kib)| positions_f64(positions) * kib / (1024.0 * 1024.0));
    if kv8
        && facts
            .position_cost
            .is_some_and(|cost| cost.kv8.is_none() && cost.normal.is_some())
    {
        findings.push(Finding::warning(
            "no published position cost with KV8; the budget uses the 16-bit number"
        ));
    }
    if pool.is_none() {
        findings.push(Finding::warning(format!(
            "no published position cost or context; the server {POOL_SIZING_PHRASE} — verify the actual pool after the start"
        )));
    }
    let max_tok = config.halogen_max_tok.unwrap_or(DEFAULT_MAX_TOK);
    let working = WORKING_GIB * f64::from(max_tok) / f64::from(DEFAULT_MAX_TOK);
    let (npu, _unknown) = memory_gib(&npu_names(config));
    let reserve_gib = config.halogen_host_reserve_gib.unwrap_or(HOST_RESERVE_GIB);
    let reserve = f64::from(u32::try_from(reserve_gib).unwrap_or(u32::MAX));
    let host_left = facts.host_total_gib - weights - pool.unwrap_or(0.0) - working - npu - reserve;
    if host_left < 0.0 {
        let host_total = facts.host_total_gib;
        findings.push(Finding::error(format!(
            "the settings need more than the machine holds: {weights:.1} GiB of weights + {pool:.1} pool + {working:.1} working + {npu:.1} NPU + {reserve:.0} reserve against {host_total:.1} GiB",
            pool = pool.unwrap_or(0.0)
        )));
    } else if host_left < COMFORT_GIB {
        findings.push(Finding::warning(format!(
            "only {host_left:.1} GiB left for everything else: past about 10 GiB the lookup table pages in from disk on every long prompt; the desktop's share comes out of the same number"
        )));
    }
    if let (Some(slots), Some(ctx)) = (config.halogen_kv_slots, ctx)
        && let Some(positions) = positions
    {
        let needed = f64::from(slots) * positions_f64(ctx.saturating_add(ANSWER_ROOM));
        if needed > positions_f64(positions) {
            findings.push(Finding::warning(format!(
                "{slots} conversations at once, a full context, and the answer budget need {needed:.0} positions; the pool holds {positions}"
            )));
        }
    }
}

/// The NPU model names the settings carry, comma-separated.
fn npu_names(config: &Config) -> Vec<String> {
    config
        .halogen_npu_models
        .as_deref()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect()
}

/// The positions as a fraction, without the precision-loss cast.
fn positions_f64(positions: u64) -> f64 {
    f64::from(u32::try_from(positions).unwrap_or(u32::MAX))
}

/// The position cost the budget uses: the 8-bit number when the 8-bit cache
/// is on and the upstream publishes one, the 16-bit number otherwise.
fn chosen_cost(cost: Option<PositionCost>, kv8: bool) -> Option<f64> {
    cost.and_then(|cost| {
        if kv8 {
            cost.kv8.or(cost.normal)
        } else {
            cost.normal
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{check_budget, check_npu, npu_names};
    use crate::{
        config::{
            Config,
            validation::{Facts, Level, PositionCost}
        },
        model_catalog::info
    };

    fn facts(weights: Option<f64>, host_total_gib: f64) -> Facts {
        Facts {
            weights_gib: weights,
            host_total_gib,
            ..Facts::default()
        }
    }

    fn gib_of(name: &str) -> f64 {
        info(name).map_or(0.0, |entry| entry.gib)
    }

    fn errors(findings: &[crate::config::validation::Finding]) -> Vec<String> {
        findings
            .iter()
            .filter(|finding| finding.level == Level::Error)
            .map(|finding| finding.text.clone())
            .collect()
    }

    #[test]
    fn the_npu_names_split_on_their_commas() {
        let config = Config {
            halogen_npu_models: Some(" decider-4b , qwen3.5-2b ".to_string()),
            ..Config::default()
        };
        assert_eq!(
            npu_names(&config),
            vec!["decider-4b".to_string(), "qwen3.5-2b".to_string()]
        );
        let config = Config::default();
        assert_eq!(npu_names(&config), Vec::<String>::new());
    }

    #[test]
    fn two_speech_to_text_models_are_refused() {
        let config = Config {
            halogen_npu_models: Some("qwen3-asr-0.6b,qwen3-asr-1.7b".to_string()),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_npu(&config, &mut findings);
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("two speech-to-text models"))
        );
    }

    #[test]
    fn a_missing_dependency_warns() {
        let config = Config {
            halogen_npu_models: Some("qwen3-reranker-0.6b".to_string()),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_npu(&config, &mut findings);
        assert!(
            findings
                .iter()
                .any(|finding| finding.text.contains("qwen3-embedding-0.6b"))
        );
    }

    #[test]
    fn the_budget_overflow_is_refused() {
        let config = Config {
            halogen_max_tok: Some(1_024),
            halogen_npu_models: Some("flux2-klein-4b".to_string()),
            ..Config::default()
        };
        let facts = facts(Some(62.1), 40.0);
        let mut findings = Vec::new();
        check_budget(&config, &facts, &mut findings);
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("more than the machine holds"))
        );
    }

    #[test]
    fn the_npu_sizes_weights_pool_and_reserve_together() {
        let weights = gib_of("qwen4-35b");
        let npu = gib_of("flux2-klein-4b");
        let config = Config {
            halogen_npu_models: Some("flux2-klein-4b".to_string()),
            ..Config::default()
        };
        let tight = facts(Some(weights), weights + npu + 20.0 + 12.6 - 1.0);
        let mut findings = Vec::new();
        check_budget(&config, &tight, &mut findings);
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("more than the machine holds")),
            "weights {weights} + NPU {npu} + reserve + working must not fit"
        );
        let roomy = facts(Some(weights), weights + npu + 20.0 + 12.6 + 30.0);
        let mut findings = Vec::new();
        check_budget(&config, &roomy, &mut findings);
        assert!(
            !errors(&findings)
                .iter()
                .any(|text| text.contains("more than the machine holds"))
        );
    }

    #[test]
    fn kv8_lowers_the_pool_and_lets_a_tight_machine_fit() {
        let facts = Facts {
            weights_gib: Some(1.0),
            position_cost: Some(PositionCost {
                normal: Some(24.7),
                kv8:    Some(14.1)
            }),
            host_total_gib: 30.0,
            ..Facts::default()
        };
        let wide = Config {
            halogen_max_tok: Some(1),
            halogen_kv_pool_positions: Some(524_288),
            halogen_kv8: Some(false),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_budget(&wide, &facts, &mut findings);
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("more than the machine holds")),
            "the 16-bit pool does not fit"
        );
        let narrow = Config {
            halogen_max_tok: Some(1),
            halogen_kv_pool_positions: Some(524_288),
            halogen_kv8: Some(true),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_budget(&narrow, &facts, &mut findings);
        assert!(
            !errors(&findings)
                .iter()
                .any(|text| text.contains("more than the machine holds")),
            "the 8-bit pool fits where the 16-bit one did not"
        );
    }

    #[test]
    fn an_unpublished_position_cost_warns_and_the_server_sizes_it() {
        let config = Config::default();
        let facts = facts(Some(17.2), 200.0);
        let mut findings = Vec::new();
        check_budget(&config, &facts, &mut findings);
        assert!(
            findings
                .iter()
                .any(|finding| finding.text.contains("sizes the pool itself"))
        );
    }

    #[test]
    fn slots_past_the_pool_warn() {
        let config = Config {
            halogen_ctx: Some(262_144),
            halogen_kv_pool_positions: Some(262_144),
            halogen_kv_slots: Some(8),
            ..Config::default()
        };
        let facts = Facts {
            weights_gib: Some(17.2),
            host_total_gib: 200.0,
            position_cost: Some(PositionCost {
                normal: Some(24.7),
                kv8:    None
            }),
            ..Facts::default()
        };
        let mut findings = Vec::new();
        check_budget(&config, &facts, &mut findings);
        assert!(
            findings
                .iter()
                .any(|finding| finding.text.contains("the pool holds"))
        );
    }
}
