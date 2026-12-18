// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Stop one NPU model: drop it from the named list and reload the server.

use crate::{
    config::Config,
    error::{AppError, AppResult},
    npu::configured_npu_ids,
};

/// The named ids without one of them.
#[must_use]
pub fn without_id(named: &[String], id: &str) -> Vec<String> {
    named
        .iter()
        .filter(|named_id| named_id.as_str() != id)
        .cloned()
        .collect()
}

/// Stop one NPU model and reload whatever runs, so the named models match
/// the new list.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `id` — the model id to stop; it must be named in the configuration.
///
/// # Errors
///
/// Returns an error when the model is not named or the reload fails.
pub async fn stop_model(config: &Config, id: &str) -> AppResult<()> {
    let named = configured_npu_ids(config);
    if !named.iter().any(|named_id| named_id == id) {
        let known = if named.is_empty() {
            "none".to_string()
        } else {
            named.join(", ")
        };
        return Err(AppError::Generic {
            message: format!("{id} is not in HALOGEN_NPU_MODELS. The named models: {known}"),
        });
    }

    let remaining = without_id(&named, id);
    let mut owned = config.clone();
    crate::cli::handlers::config::set(&mut owned, "HALOGEN_NPU_MODELS", &remaining.join(","))
        .await?;

    let port = owned.server_port();
    let api_key = owned.api_key_or_empty();
    if !crate::server::server_answers(port, &api_key)
        .await
        .unwrap_or(false)
    {
        crate::cli::output::ok(&format!(
            "{id} is off — the server is not running; the next start leaves it out."
        ));
        return Ok(());
    }

    let npu_only = crate::server::server_without_checkpoint(crate::registry::MAIN_CONTAINER);
    if remaining.is_empty() && npu_only {
        crate::server::stop_server().await?;
        crate::cli::output::ok("The last NPU model is off — the server stopped.");
        return Ok(());
    }
    if npu_only {
        crate::server::serve_npu(&owned).await?;
    } else {
        crate::cli::handlers::models::restart(&owned).await?;
    }
    crate::cli::output::ok(&format!("{id} is off — the server restarted without it."));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::without_id;

    #[test]
    fn the_named_ids_lose_exactly_one() {
        let named = vec![
            "decider-0.8b".to_string(),
            "flux2-klein-4b".to_string(),
            "qwen3-embedding-0.6b".to_string(),
        ];
        assert_eq!(
            without_id(&named, "flux2-klein-4b"),
            vec!["decider-0.8b", "qwen3-embedding-0.6b"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<String>>()
        );
    }

    #[test]
    fn an_unknown_id_leaves_the_list_alone() {
        let named = vec!["decider-0.8b".to_string()];
        assert_eq!(without_id(&named, "other"), named);
    }
}
