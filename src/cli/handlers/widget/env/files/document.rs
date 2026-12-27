// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The flat `KEY=value` document the widget reads: the status it carries, the
//! hardware telemetry bolted onto it, and the formatters that turn a value
//! into one line.

use xenon_models::rates::average;

use super::now_ms;
use crate::{
    config::Config,
    registry::{model_dir, running_added_model},
    server::{self, status::SearchStatus},
    size::gibibytes_f64,
    weights::loom_package_dir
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

/// The facts the running model's weights folder declares: the recipe, the
/// architecture and the parameter count a surface reads as the model's own
/// line, never from a table in the code.
///
/// A Loom package folder carries none of them: the package's own facts are
/// its kind and the id it serves under, which the document carries beside
/// the model name, never the figures another weights folder declares.
pub fn model_facts(
    status: &server::status::StatusOutput,
    config: &Config
) -> crate::weights::Facts {
    if loom_package_dir(config).is_some() {
        return crate::weights::Facts::default();
    }
    let Some(key) = status.model else {
        return crate::weights::Facts::default();
    };
    let dir = match running_added_model() {
        Some((_, _, dir)) => dir,
        None => model_dir(key, config)
    };
    crate::weights::Facts::read(&dir, config.halogen_checkpoint.as_deref())
}

/// The parameter count as the short form the weights folders name it in,
/// such as `35B`.
fn parameters_text(parameters: u64) -> String {
    if parameters >= 1_000_000_000 {
        format!("{}B", (parameters + 500_000_000) / 1_000_000_000)
    } else {
        format!("{}M", (parameters + 500_000) / 1_000_000)
    }
}

/// The name the document carries in `MODEL=`: the id the Loom package
/// serves under when the checkpoint names one — the configured override,
/// the manifest's own `model.id`, the folder's name, in that order — and
/// the registry label otherwise. Empty while the server does not run.
fn model_line(status: &server::status::StatusOutput, running: bool) -> String {
    if !running {
        return String::new();
    }
    status
        .loom_name
        .as_deref()
        .map_or_else(|| status.model_label(), ToString::to_string)
}

/// The flat `KEY=value` document the widget reads.
pub fn status_env(
    status: &server::status::StatusOutput,
    log_name: &str,
    decode_now: &str,
    prompt_now: &str,
    compact_ms: &str,
    facts: &crate::weights::Facts,
    models: &str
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
    put(&mut out, "MODEL", &model_line(status, running));
    put(&mut out, "MODEL_RECIPE", &show(facts.recipe.as_ref()));
    put(&mut out, "MODEL_ARCH", &show(facts.architecture.as_ref()));
    if let Some(parameters) = facts.parameters {
        put(&mut out, "MODEL_PARAMS", &parameters_text(parameters));
    }
    if let Some(kind) = status.loom_kind {
        put(&mut out, "MODEL_KIND", kind.as_str());
    }
    put(&mut out, "MODELS", models);
    let version = if status.version_names_the_engine() {
        show(status.version.as_ref())
    } else {
        String::new()
    };
    put(&mut out, "VERSION", &version);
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
/// The models the server serves as one document line: a row per model of
/// `|`-joined fields — id, display name, task, backend, context window and
/// input modalities — and the rows joined by a unit separator, so the
/// `KEY=value` document keeps one key per line. The fields are the ones the
/// server's own artifacts state; nothing here invents a figure.
///
/// # Arguments
///
/// * `body` — the `/v1/models` JSON body the running server answers with.
#[must_use]
pub fn models_rows(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return String::new();
    };
    let Some(rows) = value.get("data").and_then(serde_json::Value::as_array) else {
        return String::new();
    };
    rows.iter()
        .filter_map(|entry| {
            let id = entry.get("id").and_then(serde_json::Value::as_str)?;
            let name = entry
                .get("display_name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(id);
            let task = entry
                .get("task")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("chat");
            let backend = entry
                .get("backend")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("gpu");
            let context = entry
                .get("context_length")
                .or_else(|| entry.get("max_model_len"))
                .and_then(serde_json::Value::as_i64)
                .map_or_else(String::new, |value| value.to_string());
            let modalities = entry
                .get("architecture")
                .and_then(|arch| arch.get("input_modalities"))
                .and_then(serde_json::Value::as_array)
                .map_or_else(String::new, |list| {
                    list.iter()
                        .filter_map(serde_json::Value::as_str)
                        .collect::<Vec<_>>()
                        .join("+")
                });
            Some(format!(
                "{id}|{name}|{task}|{backend}|{context}|{modalities}"
            ))
        })
        .collect::<Vec<_>>()
        .join("\u{1F}")
}

pub fn yes_no(value: Option<bool>) -> &'static str {
    if value == Some(true) { "1" } else { "0" }
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::status_env;
    use crate::{
        config::Config,
        registry::models::ModelKey,
        server::status::StatusOutput,
        weights::{Facts, PackageKind}
    };

    #[test]
    fn the_document_names_the_running_model_the_way_the_table_does() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        status.model = Some(ModelKey::Qwen4_35B);
        let document = status_env(&status, "log.txt", "", "", "", &Facts::default(), "");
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
        let document = status_env(&status, "log.txt", "", "", "", &Facts::default(), "");
        assert!(document.contains("MODEL=\n"));
    }

    #[test]
    fn the_document_carries_the_facts_the_weights_folder_declares() {
        let mut status = StatusOutput::idle(8731);
        status.model = Some(ModelKey::Qwen4_35B);
        let facts = Facts {
            recipe: Some("ht5".to_string()),
            architecture: Some("qwen4_moe".to_string()),
            parameters: Some(35_000_000_000),
            ..Facts::default()
        };
        let document = status_env(&status, "log.txt", "", "", "", &facts, "");
        assert!(document.contains("MODEL_RECIPE=ht5\n"));
        assert!(document.contains("MODEL_ARCH=qwen4_moe\n"));
        assert!(document.contains("MODEL_PARAMS=35B\n"));
    }

    #[test]
    fn the_document_carries_the_models_the_server_answers_with() {
        let mut status = StatusOutput::idle(8731);
        status.model = Some(ModelKey::Qwen4_35B);
        let body = r#"{"data":[
            {"id":"main","display_name":"Main","context_length":262144,
             "architecture":{"input_modalities":["text","image"],"output":["text"]}},
            {"id":"decider-0.8b","task":"decision","backend":"npu"}
        ]}"#;
        let models = super::models_rows(body);
        let document = status_env(&status, "log.txt", "", "", "", &Facts::default(), &models);
        assert!(document.contains("MODELS=main|Main|chat|gpu|262144|text+image"));
        assert!(document.contains("decider-0.8b|decider-0.8b|decision|npu||"));
    }

    #[test]
    fn a_body_that_is_not_json_carries_no_models() {
        assert_eq!(super::models_rows("not json"), "");
        assert_eq!(super::models_rows(r#"{"data":[]}"#), "");
    }

    #[test]
    fn the_document_drops_the_version_under_a_loom_program() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        status.version = Some("0.25.0".to_string());
        status.kv_cache_type = Some("loom".to_string());
        status.kv_pool_positions = Some(262_144);
        status.version_match = Some(false);
        let document = status_env(&status, "log.txt", "", "", "", &Facts::default(), "");
        assert!(
            document.contains("VERSION=\n"),
            "the image version is not the engine's: {document}"
        );
        assert!(document.contains("KV_TYPE=loom\n"), "{document}");
        assert!(document.contains("KV_TOTAL=262144\n"), "{document}");
    }

    #[test]
    fn the_document_carries_the_package_kind_and_the_id_it_serves_under() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        status.model = Some(ModelKey::Qwen4_35B);
        status.loom_kind = Some(PackageKind::Speech);
        status.loom_name = Some("my-program".to_string());
        let document = status_env(&status, "log.txt", "", "", "", &Facts::default(), "");
        assert!(
            document.contains("MODEL=my-program\n"),
            "the document names the id the server answers as: {document}"
        );
        assert!(document.contains("MODEL_KIND=speech\n"), "{document}");
    }

    #[test]
    fn a_stopped_package_document_names_no_model_but_keeps_the_kind() {
        let mut status = StatusOutput::idle(8731);
        status.loom_kind = Some(PackageKind::Recognition);
        status.loom_name = Some("my-program".to_string());
        let document = status_env(&status, "log.txt", "", "", "", &Facts::default(), "");
        assert!(document.contains("MODEL=\n"), "{document}");
        assert!(
            document.contains("MODEL_KIND=recognition\n"),
            "the kind is the package's own, not the server's: {document}"
        );
    }

    #[test]
    fn a_checkpoint_document_names_no_package_kind() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        status.model = Some(ModelKey::Qwen4_35B);
        let document = status_env(&status, "log.txt", "", "", "", &Facts::default(), "");
        assert!(
            !document.contains("MODEL_KIND"),
            "a checkpoint carries no package kind: {document}"
        );
        assert!(document.contains("MODEL="), "{document}");
    }

    #[test]
    fn the_facts_stay_off_a_loom_package() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.json"), r#"{"model": {"id": "pkg"}}"#).expect("the manifest");
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        let mut status = StatusOutput::idle(8731);
        status.model = Some(ModelKey::Qwen4_35B);
        let facts = super::model_facts(&status, &config);
        assert_eq!(
            facts,
            Facts::default(),
            "a package folder declares no halogen weights facts"
        );
    }

    #[test]
    fn the_document_keeps_the_version_when_the_engine_matches() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        status.version = Some("0.25.0".to_string());
        status.kv_cache_type = Some("bf16".to_string());
        status.version_match = Some(true);
        let document = status_env(&status, "log.txt", "", "", "", &Facts::default(), "");
        assert!(document.contains("VERSION=0.25.0\n"), "{document}");
        assert!(document.contains("KV_TYPE=bf16\n"), "{document}");
    }
}
