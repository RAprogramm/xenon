// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What a prune deleted, and what the cache folder holds once it stops.

use std::path::PathBuf;
/// What a prune deleted, and what the cache folder holds once it stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pruned {
    /// The bytes the prune deleted from the prompt cache.
    pub freed_bytes:     u64,
    /// The bytes the whole cache folder holds after the prune.
    pub remaining_bytes: u64,
    /// Whether the prune brought the cache folder under the budget.
    pub under_budget:    bool,
    /// The prompt-cache subtrees the prune deleted, oldest first.
    pub removed:         Vec<PathBuf>
}
