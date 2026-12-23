// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The options the use command carries.

/// The engine options a model start carries.
#[derive(Debug, Clone, Copy, Default)]
pub struct EngineOptions {
    /// Save the engine output to a log file.
    pub log:     bool,
    /// Force the 8-bit KV cache for this start.
    pub lowvram: bool
}

/// Options for use command.
#[derive(Debug, Clone, Default)]
pub struct UseOptions {
    /// The model to load: a key, unambiguous.
    pub model:  Option<String>,
    pub force:  bool,
    pub detach: bool,
    pub engine: EngineOptions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_use_options_default() {
        let opts = UseOptions::default();
        assert!(opts.model.is_none());
        assert!(!opts.force);
    }
}
