// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Adding models from a Hugging Face author or a repository link into the
//! added-model catalog.

use crate::{
    cli::output::{hint, info, ok},
    error::AppResult,
    models::commands::dry_run::describe_add,
    registry::{
        local::{load, save},
        models::ModelKey,
        parse_source, scan
    },
    system::machine::memory
};

/// Add models from a Hugging Face author or a repository link.
///
/// The source is scanned for repositories that carry halogen weights; every
/// one the stock catalog does not already cover joins the added-model
/// catalog and shows in the model list.
///
/// Under `--dry-run` the scan runs and the description names the models it
/// would bring in, and the catalog is left as it is.
///
/// # Errors
///
/// Returns an error when the source is unusable, the listing cannot be
/// read, or the catalog cannot be saved.
pub async fn add_models(source: &str, all: bool, dry_run: bool) -> AppResult<()> {
    let source = parse_source(source)?;
    info(&format!("Scanning {} on Hugging Face...", source.display()));
    let found = scan(&source).await?;
    if found.is_empty() {
        info(&format!(
            "No models found under {} — a repository carries models when it holds a .hgn file.",
            source.display()
        ));
        return Ok(());
    }
    let (found, held_back) = if all {
        (found, 0usize)
    } else {
        let budget = memory().total * 8 / 10;
        let total = found.len();
        let fitting = found
            .iter()
            .filter(|entry| entry.model.total_bytes() <= budget)
            .cloned()
            .collect::<Vec<_>>();
        let held_back = total.saturating_sub(fitting.len());
        (fitting, held_back)
    };
    if found.is_empty() {
        info("Every model it found is larger than the machine memory can hold.");
        hint("See them all: `xenon model add <source> --all`");
        return Ok(());
    }
    if held_back > 0 {
        info(&format!(
            "{held_back} larger model(s) do not fit the machine memory and stay out of the list."
        ));
        hint("See them all: `xenon model add <source> --all`");
    }
    let stock_repos: Vec<String> = crate::registry::MODEL_KEYS
        .iter()
        .filter_map(ModelKey::source_repo)
        .collect();
    let mut catalog = load()?;
    let first_new = catalog.len();
    for model in found {
        let known = stock_repos.contains(&model.model.hf_repo)
            || catalog
                .iter()
                .any(|entry| entry.model.hf_repo == model.model.hf_repo);
        if known {
            continue;
        }
        catalog.push(model);
    }
    let fresh = &catalog[first_new..];
    if fresh.is_empty() {
        info(&format!(
            "{} is already in the model list.",
            source.display()
        ));
        return Ok(());
    }
    if dry_run {
        describe_add(&source.display(), fresh);
        return Ok(());
    }
    save(&catalog)?;
    ok(&format!(
        "Added {} model(s) from {}.",
        fresh.len(),
        source.display()
    ));
    hint("Install one: `xenon model install <name>`");
    Ok(())
}
