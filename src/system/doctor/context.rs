// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The doctor's check of the context and KV settings against the author's docs.

use super::check::Check;
use crate::{
    config::{
        Config,
        context::{ContextFault, author_facts, diagnose, native_context}
    },
    weights::loom_package_dir
};

/// Check the context the next start runs with.
///
/// A Loom program package brings its own context: the package's preset sets
/// the length when `HALOGEN_CTX` is unset, and a shaped `HALOGEN_CTX` sets
/// it. The native-engine facts of a halogen checkpoint do not bound the
/// program, so the package answers here before those facts are read.
#[must_use]
pub fn check_context(config: Option<&Config>) -> Check {
    let Some(config) = config else {
        return Check::ok("Context", "no settings loaded — the context is not checked");
    };
    if loom_package_dir(config).is_some() {
        return config.halogen_ctx.map_or_else(
            || {
                Check::ok(
                    "Context",
                    "HALOGEN_CTX is not written — the Loom package's preset sets the program's context"
                )
            },
            |ctx| {
                Check::ok(
                    "Context",
                    format!("HALOGEN_CTX={ctx} — the Loom program runs at this context length")
                )
            }
        );
    }
    let Some(ctx) = config.halogen_ctx else {
        return Check::ok(
            "Context",
            "HALOGEN_CTX is not written — Halogen Flash picks the model's native context"
        );
    };
    let Some(native) = native_context(config) else {
        return Check::warn(
            "Context",
            format!(
                "HALOGEN_CTX={ctx} — no artifact names the native context; run `xenon learn` to read the author's docs"
            )
        );
    };
    let Some(facts) = author_facts() else {
        return Check::warn(
            "Context",
            format!(
                "HALOGEN_CTX={ctx} against the native {native} — the author's flags page is not in the local knowledge base; run `xenon learn`"
            )
        );
    };
    if facts.native != native {
        return Check::ok(
            "Context",
            format!("HALOGEN_CTX={ctx} fits the model's native {native}")
        );
    }
    match diagnose(config) {
        None => Check::ok(
            "Context",
            format!("HALOGEN_CTX={ctx} fits the native {native}")
        ),
        Some(ContextFault::PastNative {
            ..
        }) => {
            let documented = facts
                .factors
                .iter()
                .map(|(target, factor)| format!("{factor} for {target}"))
                .collect::<Vec<_>>()
                .join(", ");
            Check::fail(
                "Context",
                format!(
                    "HALOGEN_CTX={ctx} is past the native {native} without documented static YaRN ({documented}) — the server stops on start; run `xenon config context {native}`, or set HALOGEN_ROPE_YARN as the weights author documents"
                )
            )
        }
        Some(ContextFault::PoolBelowContext {
            pool, ..
        }) => Check::warn(
            "Context",
            format!(
                "HALOGEN_KV_POOL_POSITIONS={pool} is below HALOGEN_CTX={ctx} — only one full-length conversation fits; raise the pool or lower HALOGEN_CTX with `xenon config context {pool}`"
            )
        ),
        Some(ContextFault::MaxTokTooHigh {
            max_tok, ..
        }) => Check::warn(
            "Context",
            format!(
                "HALOGEN_MAX_TOK={max_tok} reaches the native {native} — do not raise the prefill arena to the context"
            )
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::check_context;
    use crate::{config::Config, system::doctor::Level};

    /// A Loom program package folder holding the manifest.
    fn package_dir() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.json"), "{}").expect("the manifest");
        dir
    }

    #[test]
    fn an_unwritten_context_on_a_package_names_the_preset() {
        let dir = package_dir();
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        let check = check_context(Some(&config));
        assert_eq!(check.level, Level::Ok);
        assert!(check.detail.contains("preset"), "{}", check.detail);
        assert!(
            !check.detail.contains("native"),
            "the native-engine facts do not bound the program: {}",
            check.detail
        );
    }

    #[test]
    fn a_shaped_context_on_a_package_bounds_one_request() {
        let dir = package_dir();
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            halogen_ctx: Some(16_384),
            ..Config::default()
        };
        let check = check_context(Some(&config));
        assert_eq!(check.level, Level::Ok);
        assert!(
            check.detail.contains("HALOGEN_CTX=16384"),
            "{}",
            check.detail
        );
    }
}
