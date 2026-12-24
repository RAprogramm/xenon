// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The cost of one KV position, per model, with and without the 8-bit cache.

#[allow(unused_imports)]
use super::*;
use crate::registry::models::ModelKey;

/// The memory one KV position takes, per model, with and without the 8-bit
/// cache, in KiB. `None` means the upstream publishes no constant and the
/// server sizes the pool itself.
#[derive(Debug, Clone, Copy)]
pub struct PositionCost {
    /// Normal (16-bit) cache position cost in KiB.
    pub normal: Option<f64>,
    /// 8-bit cache position cost in KiB.
    pub kv8:    Option<f64>
}

pub const POSITIONS: &[(&str, PositionCost)] = &[
    (
        "qwen3.8",
        PositionCost {
            normal: Some(29.5),
            kv8:    Some(16.4)
        }
    ),
    (
        "qwen27b",
        PositionCost {
            normal: Some(73.0),
            kv8:    None
        }
    ),
    (
        "qwen4-35b",
        PositionCost {
            normal: Some(24.7),
            kv8:    Some(14.1)
        }
    )
];

/// The position cost of one big model.
#[must_use]
pub fn position_cost(key: ModelKey) -> PositionCost {
    POSITIONS
        .iter()
        .find(|(name, _)| *name == key.as_str())
        .map_or_else(
            || PositionCost {
                normal: None,
                kv8:    None
            },
            |(_, cost)| *cost
        )
}
