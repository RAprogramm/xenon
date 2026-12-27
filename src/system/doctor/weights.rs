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
        gibibytes_f64, loom_package_dir
    }
};

/// Check the model files and precision against the author's own folder.
///
/// A Loom program package refuses the check: the server runs the program
/// from the folder as-is, so the author's file list does not apply to it.
#[must_use]
pub fn check_weights(config: Option<&Config>) -> Check {
    let Some(config) = config else {
        return Check::ok("Weights", "no settings loaded — the files are not checked");
    };
    if let Some(package) = loom_package_dir(config) {
        return Check::ok(
            "Weights",
            format!(
                "the configured model is the Loom package {} — Halogen Flash serves the package as-is; there are no model files to check",
                package.display()
            )
        );
    }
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

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::check_weights;
    use crate::{config::Config, system::doctor::Level};

    /// A Loom program package folder holding the manifest.
    fn package_dir() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.json"), "{}").expect("the manifest");
        dir
    }

    #[test]
    fn a_package_checkpoint_names_the_package_and_checks_no_files() {
        let dir = package_dir();
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        let check = check_weights(Some(&config));
        assert_eq!(check.level, Level::Ok);
        assert!(check.detail.contains("Loom package"), "{}", check.detail);
        assert!(check.detail.contains("as-is"), "{}", check.detail);
        assert!(
            !check.detail.contains("xenon model install"),
            "the repair advice does not apply to a package: {}",
            check.detail
        );
    }

    #[test]
    fn a_regular_checkpoint_still_runs_the_file_check() {
        let config = Config {
            halogen_checkpoint: Some("qwen38-flash-next-v2.hgn".to_string()),
            ..Config::default()
        };
        let check = check_weights(Some(&config));
        assert_eq!(check.level, Level::Warn);
        assert!(
            check.detail.contains("no models directory"),
            "{}",
            check.detail
        );
    }
}
