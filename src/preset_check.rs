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

#[cfg(test)]
mod tests {
    use super::{report::warn_volatile_cache_dir, *};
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

mod check;
mod position_cost;
mod report;
mod thresholds;

pub use check::{HOST_RESERVE_GIB, cache_reset_hint, check, positions_f64};
pub use position_cost::{PositionCost, position_cost};
pub use report::{Budget, Finding, Level, Report};
