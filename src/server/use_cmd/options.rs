// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The options the use command carries.

use crate::cli::args::server::EngineKnobs;

/// Options for use command.
#[derive(Debug, Clone, Default)]
pub struct UseOptions {
    /// The model to load: a key, unambiguous.
    pub model:  Option<String>,
    pub force:  bool,
    pub detach: bool,
    pub engine: EngineKnobs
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
