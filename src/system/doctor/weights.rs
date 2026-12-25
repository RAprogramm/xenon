// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The doctor's check of the weights folder against the author's declarations.

use std::fs::read_to_string;

use super::check::Check;
use crate::{
    config::Config,
    weights::{
        Facts,
        author::{parse_file_list, parse_precision},
        gibibytes_f64
    }
};

/// Check the model files and precision against the author's own folder.
#[must_use]
pub fn check_weights(config: Option<&Config>) -> Check {
    let Some(config) = config else {
        return Check::ok("Weights", "no settings loaded — the files are not checked");
    };
    let Ok(dir) = config.configured_models_dir() else {
        return Check::warn("Weights", "no models directory in the settings");
    };
    let readme = read_to_string(dir.join("README.md")).unwrap_or_default();
    let files = parse_file_list(&readme);
    let facts = Facts::read(&dir, config.halogen_checkpoint.as_deref());
    let mut detail = Vec::new();
    if let Some(precision) = parse_precision(&readme) {
        detail.push(format!("author's precision: {precision}"));
    }
    if let Some(recipe) = &facts.recipe {
        detail.push(format!("conversion recipe: {recipe}"));
    }
    if let Some(context) = facts.context {
        detail.push(format!("context in config.json: {context}"));
    }
    if config.halogen_kv8 == Some(true) {
        detail.push(
            "HALOGEN_KV8=1 (8-bit attention cache, separate from the weights precision)"
                .to_string()
        );
    }
    if files.is_empty() {
        return Check::warn(
            "Weights",
            format!(
                "the author's file list is not in {} — run `xenon init` to check the model files",
                dir.display()
            )
        );
    }
    let mut problems = Vec::new();
    for file in &files {
        let Ok(meta) = dir.join(&file.name).metadata() else {
            if !file.optional {
                problems.push(format!(
                    "{} is missing (the author states {:.1} GiB)",
                    file.name, file.gib
                ));
            }
            continue;
        };
        let actual = gibibytes_f64(meta.len());
        let mismatch = file.bytes.map_or_else(
            || (actual - file.gib).abs() > (file.gib * 0.02).max(0.1),
            |expected| meta.len() != expected
        );
        if mismatch {
            problems.push(file.bytes.map_or_else(
                || {
                    format!(
                        "{} is {actual:.1} GiB against the author's {:.1} GiB",
                        file.name, file.gib
                    )
                },
                |expected| {
                    format!(
                        "{} is {} bytes against the author's {expected}",
                        file.name,
                        meta.len()
                    )
                }
            ));
        }
    }
    if let Some(named) = &config.halogen_checkpoint
        && !files.iter().any(|file| &file.name == named)
    {
        problems.push(format!("{named} is not in the author's file list"));
    }
    if problems.is_empty() {
        return Check::ok("Weights", detail.join("; "));
    }
    Check::fail(
        "Weights",
        format!(
            "{} — run `xenon model install qwen` to repair; {}",
            problems.join("; "),
            detail.join("; ")
        )
    )
}
