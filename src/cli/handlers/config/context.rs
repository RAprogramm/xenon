// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `config context` command: the context the next start runs with, and the
//! write that changes it.

use crate::{
    cli::{
        handlers::config::{apply_set, report_warnings, validate_set},
        output::{
            ContextReport, config_context_document, field_w, heading, hint, hint_stderr, ok,
            print_json_result, scheme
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
/// A value writes `HALOGEN_CTX` through the shared validation the `config
/// set` command runs: a context past the model's native length without the
/// documented `YaRN`, or one that leaves the KV pool below it, refuses the
/// write and reports the cause. A write that lands leaves the KV pool the
/// machine tuned as it is. The report names what the next start runs with:
/// the context of one request, the pool resident across all conversations,
/// and the conversations at once.
///
/// # Arguments
///
/// * `config` — the configuration the report reads and the write lands in.
/// * `positions` — the context to write, when the caller named one.
/// * `json` — print one JSON document instead of the report.
///
/// # Errors
///
/// Returns an error when the validation refuses the settings or the
/// settings file cannot be written.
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
        pool: config.halogen_kv_pool_positions,
        slots: config.halogen_kv_slots
    }
}

/// Write the context through the shared validation and report the machine it
/// leaves behind.
///
/// # Arguments
///
/// * `config` — the configuration the write lands in.
/// * `positions` — the context to write.
///
/// # Errors
///
/// Returns an error when the validation refuses the settings or the
/// settings file cannot be written.
async fn write(config: &mut Config, positions: u64) -> AppResult<()> {
    let path = source_path();
    let value = positions.to_string();
    let (mut candidate, verdict) = validate_set(config, CONTEXT_KEY, &value, &path)?;
    apply_set(&mut candidate, CONTEXT_KEY, &value, &path).await?;
    report_warnings(&verdict, CONTEXT_KEY);
    *config = candidate;
    ok(&format!("{CONTEXT_KEY} = {positions}"));
    hint("Next: apply it — restart the model: `xenon model restart`");
    Ok(())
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
    field_w("HALOGEN_KV_SLOTS", &slots_line(report), LABEL_WIDTH);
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

/// The KV pool line: the value the settings write, or that the server sizes
/// the pool itself, and whether the pool covers the context the next start
/// runs with.
fn pool_line(report: &ContextReport) -> String {
    let Some(context) = report.effective() else {
        return pool_value(report);
    };
    match report.pool {
        Some(pool) if pool < context => format!(
            "{pool} — below the context of {context}; raise HALOGEN_KV_POOL_POSITIONS to at \
             least {context}, or lower HALOGEN_CTX"
        ),
        Some(pool) => format!("{pool} — covers the context"),
        None => String::from("not written — the server sizes the pool itself")
    }
}

/// The pool value alone: the number the settings write, or that they write
/// none.
fn pool_value(report: &ContextReport) -> String {
    report.pool.map_or_else(
        || String::from("not written — the server sizes the pool itself"),
        |pool| pool.to_string()
    )
}

/// The `HALOGEN_KV_SLOTS` line: how many conversations generate at once —
/// the value the settings write, or that the server picks its own.
fn slots_line(report: &ContextReport) -> String {
    report.slots.map_or_else(
        || String::from("not written — the server picks its own"),
        |slots| slots.to_string()
    )
}

#[cfg(test)]
mod tests {
    use super::{ContextReport, native_line, pool_line, setting_line, slots_line};

    fn report(setting: Option<u64>, native: Option<u64>, pool: Option<u64>) -> ContextReport {
        ContextReport {
            setting,
            model: native.map(|_| String::from("qwen4-35b")),
            native,
            pool,
            slots: None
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
        assert_eq!(
            pool_line(&tight),
            "262144 — below the context of 1048576; raise HALOGEN_KV_POOL_POSITIONS to at least \
             1048576, or lower HALOGEN_CTX"
        );
        let roomy = report(Some(262_144), Some(1_048_576), Some(262_144));
        assert_eq!(pool_line(&roomy), "262144 — covers the context");
    }

    #[test]
    fn the_unwritten_pool_line_says_the_server_sizes_it() {
        let unwritten = report(None, None, None);
        assert_eq!(
            pool_line(&unwritten),
            "not written — the server sizes the pool itself"
        );
        let bare = report(Some(262_144), None, None);
        assert_eq!(
            pool_line(&bare),
            "not written — the server sizes the pool itself"
        );
    }

    #[test]
    fn the_slots_line_names_the_conversations_at_once() {
        let mut written = report(None, None, None);
        written.slots = Some(8);
        assert_eq!(slots_line(&written), "8");
        let bare = report(None, None, None);
        assert_eq!(slots_line(&bare), "not written — the server picks its own");
    }
}
