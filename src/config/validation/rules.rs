// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The context rules against the native length and the author's facts, the
//! caps the upstream refuses, and the opt-ins that change the answers.

use super::{Facts, Finding};
use crate::config::Config;

/// The largest single prefill call the upstream sizes its arena for.
const MAX_TOK_CAP: u32 = 32_768;

/// The most conversations the upstream serves at once.
const KV_SLOTS_CAP: u32 = 64;

/// The smallest indexer budget the upstream accepts.
const INDEXER_BUDGET_MIN: u32 = 2_048;

/// The largest indexer budget the upstream accepts.
const INDEXER_BUDGET_MAX: u32 = 8_192;

/// The context rules.
///
/// `HALOGEN_CTX` bounds ONE request: the most context that request may run at.
/// A context past the model's native length needs a static `YaRN`
/// configuration the weights author documents; the native length comes from
/// the artifacts the caller resolves, never from a constant here.
pub(super) fn check_context(config: &Config, facts: &Facts, findings: &mut Vec<Finding>) {
    let Some(ctx) = config.halogen_ctx else {
        return;
    };
    let Some(native) = facts.native_context else {
        return;
    };
    let yarn = config.halogen_rope_yarn.unwrap_or(0);
    if ctx > native {
        let documented = facts
            .author_facts
            .as_ref()
            .is_some_and(|facts| facts.permits(ctx, config.halogen_rope_yarn));
        if documented {
            findings.push(Finding::warning(
                "YaRN is a different model configuration, not a cache setting: quality costs about 0.4-0.6% of perplexity and speculative decode about 10%, on short prompts included"
            ));
        } else if yarn == 0 {
            findings.push(Finding::error(format!(
                "a context of {ctx} goes past the native {native} without `HALOGEN_ROPE_YARN`; the server refuses to start"
            )));
        } else {
            findings.push(Finding::error(format!(
                "a context of {ctx} passes what YaRN factor {yarn} serves; the author documents no configuration that reaches it"
            )));
        }
    } else if yarn > 0 {
        findings.push(Finding::warning(
            "YaRN rescales every position's RoPE, short prompts included; the author advises it only when the context needs it"
        ));
    }
    if yarn != 0
        && facts
            .author_facts
            .as_ref()
            .is_some_and(|facts| !facts.factors.iter().any(|(_, factor)| *factor == yarn))
    {
        findings.push(Finding::warning(format!(
            "YaRN factor {yarn} is not one the author documents"
        )));
    }
}

/// The pool rule.
///
/// `HALOGEN_KV_POOL_POSITIONS` is the memory knob: how many attention
/// positions stay resident across all conversations. A pool below
/// `HALOGEN_CTX` cannot admit one full-length request, however many
/// conversations the machine serves at once.
pub(super) fn check_pool(config: &Config, findings: &mut Vec<Finding>) {
    if let (Some(ctx), Some(pool)) = (config.halogen_ctx, config.halogen_kv_pool_positions)
        && pool < ctx
    {
        findings.push(Finding::error(format!(
            "a pool of {pool} positions holds less than one full-length request of {ctx}: the pool is the memory across all conversations, the context the most one request may use. Raise HALOGEN_KV_POOL_POSITIONS to at least {ctx}, or lower HALOGEN_CTX"
        )));
    }
}

/// The caps the upstream enforces: the prefill arena, the conversations at
/// once, and the indexer budget.
///
/// `HALOGEN_KV_SLOTS` is how many conversations generate at once; the cap is
/// the upstream's, the same for every model, and it is not the context
/// length.
pub(super) fn check_caps(config: &Config, findings: &mut Vec<Finding>) {
    if config.halogen_max_tok.is_some_and(|tok| tok > MAX_TOK_CAP) {
        findings.push(Finding::error(
            "HALOGEN_MAX_TOK past 32,768 does not fit: it sizes the prefill arena, and the server refuses to start"
        ));
    }
    if config
        .halogen_kv_slots
        .is_some_and(|slots| slots > KV_SLOTS_CAP)
    {
        findings.push(Finding::error(
            "HALOGEN_KV_SLOTS is capped at 64 by the upstream"
        ));
    }
    if let Some(budget) = config.halogen_indexer_budget
        && !(INDEXER_BUDGET_MIN..=INDEXER_BUDGET_MAX).contains(&budget)
    {
        findings.push(Finding::error(format!(
            "HALOGEN_INDEXER_BUDGET takes 2,048 to 8,192; {budget} is refused"
        )));
    }
}

/// The answer-changing opt-ins: the 8-bit KV cache, the composable context,
/// and the indexer budget past the trained value. Each warning names what
/// stops being byte-identical with the default configuration.
pub(super) fn check_answers(config: &Config, findings: &mut Vec<Finding>) {
    let kv8 = config.halogen_kv8 == Some(true);
    let composable = config.halogen_composable_context == Some(true);
    if kv8 {
        findings.push(Finding::warning(
            "the 8-bit KV cache is NUMERIC: answers sit close to, not byte-identical with, the 16-bit cache's, and disk prompt-cache files belong to one format"
        ));
    }
    if composable {
        findings.push(Finding::warning(
            "the composable context reuses work on repeated messages: a reused answer is very close to, not byte-identical to, the fresh one"
        ));
    }
    if kv8 && composable {
        findings.push(Finding::error(
            "the 8-bit KV cache and HALOGEN_COMPOSABLE_CONTEXT cannot be combined"
        ));
    }
    if config
        .halogen_indexer_budget
        .is_some_and(|budget| budget > INDEXER_BUDGET_MIN)
    {
        findings.push(Finding::warning(
            "an indexer budget above 2,048 attends more tokens than the model was trained on: long-prompt answers are not byte-identical"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{INDEXER_BUDGET_MAX, check_answers, check_caps, check_context, check_pool};
    use crate::config::{
        Config,
        context::AuthorFacts,
        validation::{Facts, Finding, Level}
    };

    fn facts(native: Option<u64>) -> Facts {
        Facts {
            native_context: native,
            ..Facts::default()
        }
    }

    fn author_facts() -> AuthorFacts {
        AuthorFacts {
            native:  262_144,
            max_ctx: 1_048_576,
            factors: vec![(1_048_576, 4), (524_288, 2)]
        }
    }

    fn config(ctx: Option<u64>, yarn: Option<u32>) -> Config {
        Config {
            halogen_ctx: ctx,
            halogen_rope_yarn: yarn,
            ..Config::default()
        }
    }

    fn errors(findings: &[Finding]) -> Vec<&str> {
        findings
            .iter()
            .filter(|finding| finding.level == Level::Error)
            .map(|finding| finding.text.as_str())
            .collect()
    }

    #[test]
    fn a_context_past_the_native_without_yarn_is_refused() {
        let mut findings = Vec::new();
        check_context(
            &config(Some(1_048_576), None),
            &facts(Some(262_144)),
            &mut findings
        );
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("without `HALOGEN_ROPE_YARN`"))
        );
    }

    #[test]
    fn a_documented_yarn_configuration_permits_the_context() {
        let mut facts = facts(Some(262_144));
        facts.author_facts = Some(author_facts());
        let mut findings = Vec::new();
        check_context(&config(Some(1_048_576), Some(4)), &facts, &mut findings);
        assert!(
            findings
                .iter()
                .all(|finding| finding.level == Level::Warning)
        );
        assert!(
            findings
                .iter()
                .any(|finding| finding.text.contains("different model configuration"))
        );
    }

    #[test]
    fn an_undocumented_yarn_factor_is_refused() {
        let mut facts = facts(Some(262_144));
        facts.author_facts = Some(author_facts());
        let mut findings = Vec::new();
        check_context(&config(Some(1_048_576), Some(9)), &facts, &mut findings);
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("no configuration that reaches it"))
        );
        assert!(
            findings
                .iter()
                .any(|finding| finding.text.contains("not one the author documents"))
        );
    }

    #[test]
    fn yarn_on_a_context_the_model_holds_natively_warns() {
        let mut findings = Vec::new();
        check_context(
            &config(Some(262_144), Some(4)),
            &facts(Some(262_144)),
            &mut findings
        );
        assert!(
            findings
                .iter()
                .any(|finding| finding.text.contains("rescales every position's RoPE"))
        );
    }

    #[test]
    fn an_unknown_native_length_names_no_context_fault() {
        let mut findings = Vec::new();
        check_context(&config(Some(1_048_576), None), &facts(None), &mut findings);
        assert_eq!(findings, Vec::<Finding>::new());
    }

    #[test]
    fn a_pool_below_the_context_is_refused() {
        let mut config = config(Some(262_144), None);
        config.halogen_kv_pool_positions = Some(131_072);
        let mut findings = Vec::new();
        check_pool(&config, &mut findings);
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("holds less than one full-length request"))
        );
    }

    #[test]
    fn a_pool_at_or_above_the_context_names_no_fault() {
        let config = Config {
            halogen_ctx: Some(262_144),
            halogen_kv_pool_positions: Some(262_144),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_pool(&config, &mut findings);
        assert_eq!(findings, Vec::<Finding>::new());
    }

    #[test]
    fn an_oversized_max_tok_is_refused() {
        let config = Config {
            halogen_max_tok: Some(65_536),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_caps(&config, &mut findings);
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("sizes the prefill arena"))
        );
    }

    #[test]
    fn slots_past_the_upstream_cap_are_refused() {
        let config = Config {
            halogen_kv_slots: Some(65),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_caps(&config, &mut findings);
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("capped at 64"))
        );
    }

    #[test]
    fn an_indexer_budget_out_of_range_is_refused() {
        let config = Config {
            halogen_indexer_budget: Some(INDEXER_BUDGET_MAX * 2),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_caps(&config, &mut findings);
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("is refused"))
        );
    }

    #[test]
    fn kv8_and_composable_each_warn_and_together_refuse() {
        let config = Config {
            halogen_kv8: Some(true),
            halogen_composable_context: Some(true),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_answers(&config, &mut findings);
        assert!(
            findings
                .iter()
                .any(|finding| finding.text.contains("NUMERIC"))
        );
        assert!(
            findings
                .iter()
                .any(|finding| finding.text.contains("reused answer"))
        );
        assert!(
            errors(&findings)
                .iter()
                .any(|text| text.contains("cannot be combined"))
        );
    }

    #[test]
    fn an_indexer_budget_past_the_trained_value_warns() {
        let config = Config {
            halogen_indexer_budget: Some(4_096),
            ..Config::default()
        };
        let mut findings = Vec::new();
        check_answers(&config, &mut findings);
        assert!(
            findings
                .iter()
                .any(|finding| finding.text.contains("not byte-identical"))
        );
        assert!(
            findings
                .iter()
                .all(|finding| finding.level == Level::Warning)
        );
    }
}
