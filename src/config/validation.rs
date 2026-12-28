// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The shared semantic validation of the engine startup parameters.
//!
//! Every path that writes an engine parameter runs the settings through here
//! before the next start uses them: the context rules against the model's
//! native length, the caps the upstream refuses, the answer-changing
//! opt-ins, and the memory budget of the machine.
//!
//! The figures come from artifacts, never from a table in this crate: the
//! native length from the weights folder or the upstream catalog, the `YaRN`
//! configurations from the author's own flags page, the weights and the NPU
//! sizes from the model catalog, the host memory from the machine. Each
//! parameter bounds its own thing — `HALOGEN_CTX` the context of ONE request,
//! `HALOGEN_KV_POOL_POSITIONS` the attention positions resident across all
//! conversations, `HALOGEN_KV_SLOTS` the conversations generating at once —
//! and the checks never conflate them.

mod budget;
mod rules;

pub use budget::PositionCost;

use crate::config::{Config, context::AuthorFacts};

/// The phrase that marks the pool-budget note.
///
/// The validation reports it when no artifact publishes the cost of one KV
/// position; the CLI shows it only when the write touches a
/// memory-affecting key, so an unrelated write stays silent about the pool
/// the server will size.
pub const POOL_SIZING_PHRASE: &str = "sizes the pool itself";

/// How severe one finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// The upstream refuses to start or the input is invalid.
    Error,
    /// The upstream warns; the start works and the behavior changes.
    Warning
}

/// One finding the validation reports.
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

/// The findings of one validation run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// The findings, in check order.
    pub findings: Vec<Finding>
}

impl Verdict {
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

/// The model and machine facts the validation reads beside the settings.
///
/// Every figure comes from an artifact the caller resolves: the native length
/// from the weights folder or the upstream catalog, the `YaRN` configurations
/// from the author's flags page, the weights and the position cost from the
/// model artifacts, the host memory from the machine. None of them is a
/// constant in this crate.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// The context the model holds without a rescaling setting, in positions.
    pub native_context: Option<u64>,
    /// The `YaRN` configurations the weights author documents.
    pub author_facts:   Option<AuthorFacts>,
    /// The resident weights of the big model, in GiB.
    pub weights_gib:    Option<f64>,
    /// The cost of one KV position, when the upstream publishes one.
    pub position_cost:  Option<PositionCost>,
    /// The memory the machine holds, in GiB.
    pub host_total_gib: f64
}

/// Validate one set of settings against the machine and the model facts.
///
/// The checks run in a fixed order — context, pool, caps, the answer-changing
/// opt-ins, the NPU rules, the memory budget — and collect every finding
/// instead of stopping at the first.
#[must_use]
pub fn validate(config: &Config, facts: &Facts) -> Verdict {
    let mut findings = Vec::new();
    rules::check_context(config, facts, &mut findings);
    rules::check_pool(config, &mut findings);
    rules::check_caps(config, &mut findings);
    rules::check_answers(config, &mut findings);
    budget::check_npu(config, &mut findings);
    budget::check_budget(config, facts, &mut findings);
    Verdict {
        findings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn facts() -> Facts {
        Facts {
            native_context: Some(262_144),
            weights_gib: Some(17.2),
            host_total_gib: 120.0,
            ..Facts::default()
        }
    }

    #[test]
    fn the_default_settings_fit_the_machine() {
        let verdict = validate(&Config::default(), &facts());
        assert!(
            verdict
                .findings
                .iter()
                .all(|finding| finding.level == Level::Warning)
        );
        assert!(verdict.fits());
    }

    #[test]
    fn every_check_runs_and_reports_in_order() {
        let config = Config {
            halogen_ctx: Some(1_048_576),
            halogen_kv_pool_positions: Some(131_072),
            halogen_kv8: Some(true),
            ..Config::default()
        };
        let verdict = validate(&config, &facts());
        assert!(!verdict.fits());
        assert!(
            verdict
                .errors()
                .any(|finding| finding.text.contains("without `HALOGEN_ROPE_YARN`"))
        );
        assert!(verdict.errors().any(|finding| {
            finding
                .text
                .contains("holds less than one full-length request")
        }));
        assert!(
            verdict
                .warnings()
                .any(|finding| finding.text.contains("NUMERIC"))
        );
    }
}
