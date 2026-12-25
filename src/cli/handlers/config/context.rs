// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `config context` command: the context the next start runs with, and the
//! write that changes it.

use crate::{
    cli::{
        handlers::config::apply_set,
        output::{
            ContextReport, config_context_document, field_w, heading, hint, hint_stderr, ok,
            print_json_result, scheme, warn
        }
    },
    config::{Config, source_path},
    error::AppResult,
    registry::{ModelRegistry, held_context},
    server::last_used_model
};

/// The width the labels of the report align to.
const LABEL_WIDTH: usize = 26;

/// The setting the command reads and writes.
const CONTEXT_KEY: &str = "HALOGEN_CTX";

/// Report the context the next start runs with, or write a new one and report.
///
/// A value writes `HALOGEN_CTX` and leaves every other setting alone. The KV
/// pool the machine tuned stays as it is: the command names it when the context
/// outgrew it, and changes nothing.
///
/// # Arguments
///
/// * `config` — the configuration the report reads and the write lands in.
/// * `positions` — the context to write, when the caller named one.
/// * `json` — print one JSON document instead of the report.
///
/// # Errors
///
/// Returns an error when the settings file cannot be written.
pub async fn run(config: &mut Config, positions: Option<u64>, json: bool) -> AppResult<()> {
    if let Some(positions) = positions {
        write(config, positions).await?;
    }
    let report = read(config);
    if json {
        print_json_result(Ok(config_context_document(&report)))?;
        hint_stderr("Next: change it — `xenon config context <POSITIONS>`");
        return Ok(());
    }
    print_report(&report);
    Ok(())
}

/// The facts the report reads from the settings and the machine.
///
/// The model is the one `xenon start` loads: the last used model, which is the
/// model the next start runs with.
fn read(config: &Config) -> ContextReport {
    let model = last_used_model();
    let native = model.and_then(|key| held_context(&ModelRegistry::from_key(key), config));
    ContextReport {
        setting: config.halogen_ctx,
        model: model.map(|key| key.to_string()),
        native,
        pool: config.halogen_kv_pool_positions
    }
}

/// Write the context and report the machine it leaves behind.
///
/// # Arguments
///
/// * `config` — the configuration the write lands in.
/// * `positions` — the context to write.
///
/// # Errors
///
/// Returns an error when the settings file cannot be written.
async fn write(config: &mut Config, positions: u64) -> AppResult<()> {
    apply_set(config, CONTEXT_KEY, &positions.to_string(), &source_path()).await?;
    ok(&format!("{CONTEXT_KEY} = {positions}"));
    warn_short_pool(config);
    hint("Next: apply it — restart the model: `xenon model restart`");
    Ok(())
}

/// Warn when the KV pool the machine tuned is smaller than the context.
///
/// The pool is deliberately narrower than the context on a tuned machine, so
/// the command names the setting and leaves the value to the reader.
///
/// # Arguments
///
/// * `config` — the configuration that holds both values.
fn warn_short_pool(config: &Config) {
    let Some(pool) = config.halogen_kv_pool_positions else {
        return;
    };
    let Some(context) = config.halogen_ctx else {
        return;
    };
    if pool < context {
        warn(&format!(
            "HALOGEN_KV_POOL_POSITIONS is {pool}, below the context of {context} — raise \
             HALOGEN_KV_POOL_POSITIONS or lower HALOGEN_CTX."
        ));
    }
}

/// Print the report on stdout.
///
/// # Arguments
///
/// * `report` — the facts the lines carry.
fn print_report(report: &ContextReport) {
    heading(scheme(), "Context — what the next start runs with");
    field_w(CONTEXT_KEY, &setting_line(report), LABEL_WIDTH);
    match &report.model {
        Some(model) => {
            field_w("Model", model, LABEL_WIDTH);
            field_w("Native context", &native_line(report), LABEL_WIDTH);
        }
        None => field_w("Model", "none selected", LABEL_WIDTH)
    }
    field_w("HALOGEN_KV_POOL_POSITIONS", &pool_line(report), LABEL_WIDTH);
}

/// The `HALOGEN_CTX` line: the value the settings write, or that they write
/// none.
fn setting_line(report: &ContextReport) -> String {
    report.setting.map_or_else(
        || String::from("not written — Halogen Flash picks its own"),
        |value| value.to_string()
    )
}

/// The native context line: the length the model holds, and what the setting
/// does against it.
fn native_line(report: &ContextReport) -> String {
    let native = report
        .native
        .map_or_else(|| String::from("—"), |value| value.to_string());
    match (report.setting, report.native) {
        (Some(setting), Some(native)) if setting > native => {
            format!("{native} — HALOGEN_CTX asks for more than the model holds")
        }
        (Some(_), Some(_)) => format!("{native} — the setting fits"),
        _ => native
    }
}

/// The KV pool line: the value the settings write, and whether it covers the
/// context the next start runs with.
fn pool_line(report: &ContextReport) -> String {
    let pool = report
        .pool
        .map_or_else(|| String::from("not written"), |value| value.to_string());
    match (report.pool, report.effective()) {
        (Some(pool), Some(context)) if pool < context => format!("{pool} — below the context"),
        (Some(pool), Some(_)) => format!("{pool} — covers the context"),
        _ => pool
    }
}

#[cfg(test)]
mod tests {
    use super::{ContextReport, native_line, pool_line, setting_line};

    fn report(setting: Option<u64>, native: Option<u64>, pool: Option<u64>) -> ContextReport {
        ContextReport {
            setting,
            model: native.map(|_| String::from("qwen4-35b")),
            native,
            pool
        }
    }

    #[test]
    fn an_unwritten_setting_says_the_default_runs() {
        assert_eq!(
            setting_line(&report(None, None, None)),
            "not written — Halogen Flash picks its own"
        );
        assert_eq!(setting_line(&report(Some(4096), None, None)), "4096");
    }

    #[test]
    fn the_native_line_says_whether_the_setting_fits() {
        let fits = report(Some(262_144), Some(1_048_576), None);
        assert_eq!(native_line(&fits), "1048576 — the setting fits");
        let past = report(Some(2_097_152), Some(1_048_576), None);
        assert!(
            native_line(&past).contains("asks for more"),
            "{}",
            native_line(&past)
        );
        let bare = report(None, Some(1_048_576), None);
        assert_eq!(native_line(&bare), "1048576");
    }

    #[test]
    fn the_pool_line_reads_against_the_context_that_runs() {
        let tight = report(Some(1_048_576), Some(1_048_576), Some(262_144));
        assert_eq!(pool_line(&tight), "262144 — below the context");
        let roomy = report(Some(262_144), Some(1_048_576), Some(262_144));
        assert_eq!(pool_line(&roomy), "262144 — covers the context");
        let unwritten = report(None, None, None);
        assert_eq!(pool_line(&unwritten), "not written");
    }
}
