// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Pre-flight check before starting a model.

use std::env::var;

use crate::{
    error::{AppError, AppResult},
    registry::{models::ModelKey, npu::host_memory_gib}
};

/// Pre-flight check before starting a model.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn check_start_preflight(model: ModelKey) -> AppResult<()> {
    if var("XENON_SKIP_PREFLIGHT").unwrap_or_default() == "1" {
        return Ok(());
    }
    let min_mem = min_free_mem_gib_for_model(model);
    let free = host_memory_gib();
    if let Some(free_gib) = free
        && free_gib < min_mem
    {
        return Err(AppError::InsufficientResources {
            resource: "host memory".to_string(),
            have:     free_gib,
            need:     min_mem
        });
    }
    Ok(())
}

const fn min_free_mem_gib_for_model(model: ModelKey) -> u64 {
    match model {
        ModelKey::Inkling | ModelKey::Flint => 8,
        ModelKey::Qwen | ModelKey::Qwen27B => 16,
        ModelKey::Qwen4_35B => 32
    }
}

#[cfg(test)]
mod tests {
    use super::{ModelKey, min_free_mem_gib_for_model};

    #[test]
    fn test_min_free_mem() {
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen), 16);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen27B), 16);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen4_35B), 32);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Inkling), 8);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Flint), 8);
    }
}
