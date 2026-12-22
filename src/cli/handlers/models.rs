// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the models.

use crate::{
    cli::{args::ModelsCmd, output::ColorScheme},
    config::Config,
    error::AppResult,
    models::{
        commands::{add_models, detail_model, install_model, remove_model, switch_model},
        status::show,
        table::print_models_table
    },
    npu::execute_npu,
    server::{last_used_model, running_model_key, stop_server}
};

/// Run the model command the caller chose.
///
/// # Errors
///
/// Returns an error when the requested model action fails.
pub async fn run(config: &Config, cmd: ModelsCmd, colors: &ColorScheme) -> AppResult<()> {
    match cmd {
        ModelsCmd::List {
            filter,
            group,
            sort,
            reverse,
            names_only
        } => print_models_table(config, filter, group, sort, reverse, names_only, colors).await,
        ModelsCmd::Add {
            source,
            all
        } => add_models(&source, all).await,
        ModelsCmd::Install {
            model,
            yes
        } => install_model(config, model, yes).await,
        ModelsCmd::Remove {
            model,
            yes
        } => remove_model(config, model, yes).await,
        ModelsCmd::Use {
            model,
            force,
            detach,
            engine
        } => {
            switch_model(
                config,
                model,
                force,
                detach,
                crate::server::EngineOptions {
                    log:     engine.log,
                    lowvram: engine.lowvram
                }
            )
            .await
        }
        ModelsCmd::Restart => restart(config).await,
        ModelsCmd::Npu(npu_cmd) => execute_npu(config, npu_cmd).await,
        ModelsCmd::Status => show(config).await,
        ModelsCmd::Detail {
            model
        } => detail_model(config, model).await
    }
}

/// Restart the running model, or the last used one, and wait until it answers.
///
/// # Errors
///
/// Returns an error when no model exists to restart or the restart fails.
pub async fn restart(config: &Config) -> AppResult<()> {
    let running = running_model_key()?;
    let target =
        running
            .or_else(last_used_model)
            .ok_or_else(|| crate::error::AppError::Generic {
                message: "Nothing to restart. Start a model: `xenon model use <model>`"
                    .to_string()
            })?;
    stop_server().await?;
    switch_model(
        config,
        Some(target.to_string()),
        true,
        false,
        crate::server::EngineOptions::default()
    )
    .await
}
