// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the models.

use crate::{
    cli::{args::ModelsCmd, output::ColorScheme},
    config::Config,
    error::AppResult,
    models::{
        commands::{detail_model, install_model, remove_model, switch_model},
        table::print_models_table
    }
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
        ModelsCmd::Restart => {
            crate::server::stop_server().await?;
            switch_model(
                config,
                None,
                true,
                false,
                crate::server::EngineOptions::default()
            )
            .await
        }
        ModelsCmd::Status => crate::models::status::show(config).await,
        ModelsCmd::Detail {
            model
        } => detail_model(config, model).await
    }
}
