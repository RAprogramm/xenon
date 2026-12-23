// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The persisted last-used model state.

use crate::{
    config::state::{
        last_used_model as stored_last_used_model, set_last_used_model as store_last_used_model
    },
    error::AppResult,
    registry::models::ModelKey
};

/// Get the last used model.
#[must_use]
pub fn last_used_model() -> Option<ModelKey> {
    stored_last_used_model().and_then(|s| s.parse().ok())
}

/// Set the last used model.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn set_last_used_model(model: ModelKey) -> AppResult<()> {
    store_last_used_model(&model.to_string())
}

/// The recorded last-used model as a name, stock or added.
///
/// The name is the raw record: an added model parses no `ModelKey`, and the
/// use flow resolves the name through the catalogs instead.
#[must_use]
pub fn last_used_name() -> Option<String> {
    stored_last_used_model()
}

/// Set the last used model by name, stock or added.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn set_last_used_name(name: &str) -> AppResult<()> {
    store_last_used_model(name)
}
