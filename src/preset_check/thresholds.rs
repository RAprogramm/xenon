// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The threshold arithmetic: the NPU weights, the context pool, the caps,
//! and the memory budget of one preset.

use crate::{
    model_catalog::{Rule, memory_gib, rule_violations},
    preset::Preset,
    preset_check::{Budget, Finding, HOST_RESERVE_GIB, PositionCost, Report, positions_f64},
    registry::models::ModelKey
};

pub(super) fn check_npu(preset: &Preset, report: &mut Report) {
    if preset.npu.models.is_empty() {
        return;
    }
    for violation in rule_violations(&preset.npu.models) {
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
    let (total, unknown) = memory_gib(&preset.npu.models);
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
pub(super) fn check_context(key: ModelKey, preset: &Preset, report: &mut Report) {
    let Some(ctx) = preset.model.ctx else {
        return;
    };
    let yarn = preset.model.rope_yarn.unwrap_or(0);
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
                    if preset.model.max_tok.is_some_and(|tok| tok > 16_384) {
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
pub(super) fn check_caps(preset: &Preset, report: &mut Report) {
    if preset.model.max_tok.is_some_and(|tok| tok > 32_768) {
        report.findings.push(Finding::error(
            "HALOGEN_MAX_TOK past 32,768 does not fit: it sizes the prefill arena, and the server refuses to start"
        ));
    }
    if preset.model.kv_slots.is_some_and(|slots| slots > 64) {
        report.findings.push(Finding::error(
            "HALOGEN_KV_SLOTS is capped at 64 by the upstream"
        ));
    }
    if let Some(budget) = preset.model.indexer_budget {
        if !(2_048..=8_192).contains(&budget) {
            report.findings.push(Finding::error(format!(
                "HALOGEN_INDEXER_BUDGET takes 2,048 to 8,192; {budget} is refused"
            )));
        } else if budget > 2_048 {
            report.findings.push(Finding::warning(
                "an indexer budget above 2,048 attends more tokens than the model was trained on: long-prompt answers are not byte-identical"
            ));
        }
    }
    if preset.model.kv8 == Some(true) {
        report.findings.push(Finding::warning(
            "the 8-bit KV cache is NUMERIC: answers sit close to, not byte-identical with, the 16-bit cache's, and disk prompt-cache files belong to one format"
        ));
    }
}

/// The memory budget: weights, pool, working memory, NPU, reserve.
pub(super) fn check_budget(
    name: &str,
    weights: f64,
    cost: Option<PositionCost>,
    preset: &Preset,
    host_total_gib: f64,
    report: &mut Report
) {
    let ctx = preset.model.ctx.unwrap_or(262_144);
    let positions = preset.model.kv_pool.unwrap_or(2 * ctx);
    let kv8 = preset.model.kv8 == Some(true);
    let chosen = cost.and_then(|cost| {
        if kv8 {
            cost.kv8.or(cost.normal)
        } else {
            cost.normal
        }
    });
    let pool = chosen.map(|kib| positions_f64(positions) * kib / (1024.0 * 1024.0));
    if kv8
        && cost
            .as_ref()
            .is_some_and(|cost| cost.kv8.is_none() && cost.normal.is_some())
    {
        report.findings.push(Finding::warning(format!(
            "no published position cost with KV8 for {name}; the budget uses the 16-bit number"
        )));
    }
    if pool.is_none() {
        report.findings.push(Finding::warning(format!(
            "{name} publishes no position cost; the server sizes the pool itself — verify the actual pool after the start"
        )));
    }
    let max_tok = preset.model.max_tok.unwrap_or(32_768);
    let working = 12.6 * f64::from(max_tok) / 32_768.0;
    let (npu, unknown) = memory_gib(&preset.npu.models);
    let host_left =
        host_total_gib - weights - pool.unwrap_or(0.0) - working - npu - HOST_RESERVE_GIB;
    if host_left < 0.0 {
        report.findings.push(Finding::error(format!(
            "the preset needs more than the machine holds: {weights:.1} GiB of model files + {pool:.1} pool + {working:.1} working + {npu:.1} NPU + {HOST_RESERVE_GIB} reserve against {host_total_gib:.1} GiB",
            pool = pool.unwrap_or(0.0)
        )));
    } else if host_left < 10.0 {
        report.findings.push(Finding::warning(format!(
            "only {host_left:.1} GiB left for everything else: past about 10 GiB the lookup table pages in from disk on every long prompt; the desktop's share comes out of the same number"
        )));
    }
    let per_session = ctx + 8_192;
    if let Some(slots) = preset.model.kv_slots {
        let needed = f64::from(slots) * positions_f64(per_session);
        if needed > positions_f64(positions) {
            report.findings.push(Finding::warning(format!(
                "{slots} chats at once, a full context, and the answer budget need {needed:.0} positions; the pool holds {positions}"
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
