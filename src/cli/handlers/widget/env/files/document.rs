// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The flat `KEY=value` document the widget reads: the status it carries, the
//! hardware telemetry bolted onto it, and the formatters that turn a value
//! into one line.

use xenon_models::rates::average;

use super::now_ms;
use crate::{
    server::{self, status::SearchStatus},
    size::gibibytes_f64
};

/// The hardware telemetry of the machine, as extra `KEY=value` lines.
pub fn append_telemetry(document: &mut String, telemetry: &xenon_models::telemetry::Telemetry) {
    let Some(gpu) = &telemetry.gpu else {
        return;
    };
    let put_opt = |document: &mut String, key: &str, value: Option<String>| {
        if let Some(text) = value.filter(|text| !text.is_empty()) {
            put(document, key, &text);
        }
    };
    put_opt(
        document,
        "GPU_TEMP_C",
        gpu.temperature_c.map(|value| format!("{value:.0}"))
    );
    put_opt(
        document,
        "GPU_JUNCTION_C",
        gpu.junction_c.map(|value| format!("{value:.0}"))
    );
    put_opt(
        document,
        "GPU_POWER_W",
        gpu.power_w.map(|value| format!("{value:.0}"))
    );
    put_opt(
        document,
        "GPU_BUSY",
        gpu.busy.map(|value| format!("{:.0}", value * 100.0))
    );
    put_opt(
        document,
        "VRAM_USED_GIB",
        gpu.vram_used
            .map(|bytes| format!("{:.1}", gibibytes_f64(bytes)))
    );
    put_opt(
        document,
        "VRAM_TOTAL_GIB",
        gpu.vram_total
            .map(|bytes| format!("{:.0}", gibibytes_f64(bytes)))
    );
    put_opt(
        document,
        "GTT_USED_GIB",
        gpu.gtt_used
            .map(|bytes| format!("{:.1}", gibibytes_f64(bytes)))
    );
    put_opt(
        document,
        "GTT_TOTAL_GIB",
        gpu.gtt_total
            .map(|bytes| format!("{:.0}", gibibytes_f64(bytes)))
    );
}

/// The flat `KEY=value` document the widget reads.
pub fn status_env(
    status: &server::status::StatusOutput,
    log_name: &str,
    decode_now: &str,
    prompt_now: &str,
    compact_ms: &str
) -> String {
    let running = status.is_running();
    let search = match status.search_status {
        SearchStatus::Running => "running",
        SearchStatus::Unreachable => "unreachable",
        SearchStatus::Stopped => "stopped",
        SearchStatus::NotSetup => "not-setup"
    };
    let mut out = String::new();
    put(&mut out, "SCHEMA", "1");
    put(&mut out, "UPDATED_MS", &now_ms().to_string());
    put(&mut out, "RUNNING", if running { "1" } else { "0" });
    put(&mut out, "MODEL", &status.model_label());
    put(&mut out, "VERSION", &show(status.version.as_ref()));
    put(&mut out, "PORT", &status.port.to_string());
    put(&mut out, "CONTAINER", &status.container_status);
    put(&mut out, "CONTEXT", &show(status.context.as_ref()));
    put(
        &mut out,
        "CONTEXT_USED",
        &show(status.context_used_positions.as_ref())
    );
    put(&mut out, "VISION", yes_no(status.vision));
    put(&mut out, "SLOTS", &show(status.slots.as_ref()));
    put(&mut out, "IN_FLIGHT", &show(status.in_flight.as_ref()));
    put(&mut out, "QUEUED", &show(status.queued.as_ref()));
    put(&mut out, "DECODE_TOK_S", decode_now);
    put(&mut out, "PROMPT_TOK_S", prompt_now);
    put(
        &mut out,
        "DECODE_AVG_TOK_S",
        &decimal(average(
            status.metrics.generated_tokens_total,
            status.metrics.decode_seconds_total
        ))
    );
    put(
        &mut out,
        "PROMPT_AVG_TOK_S",
        &decimal(average(
            status.metrics.prompt_tokens_total,
            status.metrics.prompt_seconds_total
        ))
    );
    put(
        &mut out,
        "GENERATED",
        &show(status.metrics.generated_tokens_total.as_ref())
    );
    put(
        &mut out,
        "REQUESTS",
        &show(status.metrics.requests_total.as_ref())
    );
    put(&mut out, "BUSY_FOR", &decimal(status.metrics.busy_for_s));
    put(&mut out, "DRAFTER", &show(status.drafter.as_ref()));
    put(
        &mut out,
        "DRAFT_TOTAL",
        &show(status.metrics.draft_tokens_total.as_ref())
    );
    put(
        &mut out,
        "DRAFT_ACCEPTED",
        &show(status.metrics.draft_accepted_total.as_ref())
    );
    put(
        &mut out,
        "COMPACT",
        &show(status.metrics.compact_total.as_ref())
    );
    put(&mut out, "COMPACT_MS", compact_ms);
    put(
        &mut out,
        "KV_USED",
        &show(status.metrics.kv_used_positions.as_ref())
    );
    put(
        &mut out,
        "KV_TOTAL",
        &show(status.kv_pool_positions.as_ref())
    );
    put(&mut out, "KV_TYPE", &show(status.kv_cache_type.as_ref()));
    put(&mut out, "SEARCH", search);
    put(&mut out, "NPU", &status.npu_sidecars.join(","));
    put(&mut out, "LOG", log_name);
    out
}

/// Append one `KEY=value` line.
pub fn put(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push('=');
    out.push_str(value);
    out.push('\n');
}

/// The value of an optional field, empty when it is missing.
pub fn show<T: std::fmt::Display>(value: Option<&T>) -> String {
    value.map_or_else(String::new, ToString::to_string)
}

/// A rate with one decimal, empty when it is missing.
pub fn decimal(value: Option<f64>) -> String {
    value.map_or_else(String::new, |value| format!("{value:.1}"))
}

/// `1` or `0` for an optional flag.
pub fn yes_no(value: Option<bool>) -> &'static str {
    if value == Some(true) { "1" } else { "0" }
}

#[cfg(test)]
mod tests {
    use super::status_env;
    use crate::{registry::models::ModelKey, server::status::StatusOutput};

    #[test]
    fn the_document_names_the_running_model_the_way_the_table_does() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        status.model = Some(ModelKey::Qwen4_35B);
        let document = status_env(&status, "log.txt", "", "", "");
        let model = document
            .lines()
            .find_map(|line| line.strip_prefix("MODEL="))
            .expect("the MODEL line");
        assert_eq!(model, status.model_label());
        assert_ne!(model, "");
    }

    #[test]
    fn a_status_that_does_not_run_names_no_model() {
        let status = StatusOutput::idle(8731);
        let document = status_env(&status, "log.txt", "", "", "");
        assert!(document.contains("MODEL=\n"));
    }
}
