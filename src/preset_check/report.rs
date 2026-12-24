// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The findings the report collects, the level each one carries, and whether
//! the preset still fits the machine.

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

/// The cache directory on a filesystem the upstream refuses.
///
/// The docs name the failure: a tmpfs or an overlay is refused and the cache
/// stays in RAM only, silently.
pub fn warn_volatile_cache_dir(dir: &str, filesystem: Option<String>, report: &mut Report) {
    const VOLATILE: [&str; 4] = ["tmpfs", "ramfs", "overlay", "devtmpfs"];
    if let Some(fstype) = filesystem
        && VOLATILE.contains(&fstype.as_str())
    {
        report.findings.push(Finding::warning(format!(
            "the prompt-cache directory {dir} sits on {fstype}: the upstream refuses direct I/O there and the cache stays in RAM only"
        )));
    }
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
