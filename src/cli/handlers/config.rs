// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The command that reads and changes the settings.

pub mod context;

use std::io::{Write, stdout};

use crate::{
    cli::{
        handlers::{
            models::restart,
            npu::{autostart_disable_cmd, autostart_enable_cmd}
        },
        output::{
            CONFIG_LIST_FIELDS, config_get_document, config_list_document, field, field_w, hint,
            hint_stderr, info, mask_secret, ok, print_json_result, scheme, select_fields, warn
        }
    },
    config::{
        Config, context as engine_context, fields,
        loader::{generate_api_key, remove_config_key, rewrite_config_key},
        source_path, validation
    },
    error::{AppError, AppResult},
    integrations::{
        claude::{settings_point_at_server, sync_claude_config, update_api_key},
        shell_env::write_api_key
    },
    model_catalog,
    registry::{model_dir, size::dir_size_recursive},
    server,
    setup::writer::write_config,
    system::machine,
    weights::gibibytes_f64
};

/// The keys whose values print masked.
const SECRET_MARKERS: &[&str] = &["API_KEY", "TOKEN", "SECRET"];

/// Show the file the settings live in.
pub fn path() {
    println!("{}", source_path().display());
}

/// List the settings with their values.
///
/// With `--json` the keys and their masked values go out as one document;
/// the file the settings live in stays a fact of the terminal report.
///
/// # Errors
///
/// Returns an error when the configuration cannot be read or a requested
/// field is unknown.
pub fn list(
    config: &Config,
    json: bool,
    limit: Option<usize>,
    fields_selected: &[String]
) -> AppResult<()> {
    if json {
        let selected = select_fields(CONFIG_LIST_FIELDS, fields_selected)?;
        let document = config_list_document(config, limit, &selected);
        print_json_result(Ok(document))?;
        hint_stderr(
            "Next: change one — `xenon config set <KEY> <VALUE>`, one value — `xenon config get <KEY>`"
        );
        return Ok(());
    }
    let colors = scheme();
    let mut out = stdout().lock();
    let _ = writeln!(
        out,
        "{}",
        colors.colorize("bold", "Settings — the file they live in")
    );
    field("File", &source_path().display().to_string());
    let _ = out.write_all(b"\n");
    for key in fields::all_keys() {
        let value = masked(
            key,
            &fields::try_get_all(config, key).unwrap_or_else(|| "—".to_string())
        );
        field_w(key, &value, 28);
    }
    hint(
        "Next: change one — `xenon config set <KEY> <VALUE>`, one value — `xenon config get <KEY>`"
    );
    Ok(())
}

/// Show one setting.
///
/// The key names the setting in any case the settings file itself tolerates. A
/// setting the file leaves out reports its key with no value: the default runs,
/// and the line on stderr says so.
///
/// With `--json` the key and its value go out as one document; a setting the
/// file leaves out carries a null value.
///
/// # Errors
///
/// Returns an error when no setting carries the key.
pub fn show(config: &Config, key: &str, json: bool) -> AppResult<()> {
    let key = key.to_ascii_uppercase();
    if !fields::known(&key) {
        return Err(AppError::UnknownKey {
            key
        });
    }
    let value = fields::try_get_all(config, &key);
    if json {
        print_json_result(Ok(config_get_document(&key, value.as_deref())))?;
    } else if let Some(ref value) = value {
        println!("{}", masked(&key, value));
    } else {
        println!("{key}");
    }
    if value.is_none() {
        hint_stderr("Not written — Halogen Flash picks its own.");
    }
    Ok(())
}

/// The keys whose write changes what the machine holds in memory: the
/// context of one request, the pool resident across all conversations, the
/// conversations at once, the cache format, and the prefill call.
const MEMORY_KEYS: &[&str] = &[
    "HALOGEN_CTX",
    "HALOGEN_KV_POOL_POSITIONS",
    "HALOGEN_KV_SLOTS",
    "HALOGEN_KV8",
    "HALOGEN_MAX_TOK"
];

/// The candidate the write would leave behind, checked before it lands.
///
/// Clones the settings, applies the key to the clone, and runs the shared
/// validation against the machine and the model facts. An error-level
/// finding refuses the write and reports every cause; the verdict carries
/// the warning-level findings for the caller to print after the file
/// carries the value.
///
/// # Errors
///
/// Returns `UnknownKey` when the key names no setting, and `ConfigInvalid`
/// when the validation refuses the candidate.
pub(crate) fn validate_set(
    config: &Config,
    key: &str,
    value: &str,
    path: &std::path::Path
) -> AppResult<(Config, validation::Verdict)> {
    let mut candidate = config.clone();
    if !fields::try_set_all(&mut candidate, key, value, &path.display().to_string())? {
        return Err(AppError::UnknownKey {
            key: key.to_string()
        });
    }
    let verdict = validation::validate(&candidate, &resolved_facts(&candidate));
    if !verdict.fits() {
        return Err(AppError::ConfigInvalid {
            path:   path.display().to_string(),
            reason: refusal(&verdict)
        });
    }
    Ok((candidate, verdict))
}

/// Print the warning-level findings the validation collected.
///
/// The pool-budget note — the one that fires when no artifact publishes the
/// cost of one KV position — reaches the terminal only when the write
/// touches a memory-affecting key; a write to any other key stays silent
/// about the pool the server will size.
///
/// # Arguments
///
/// * `verdict` — the findings the validation collected.
/// * `key` — the key the write touches.
pub(crate) fn report_warnings(verdict: &validation::Verdict, key: &str) {
    for finding in verdict.warnings() {
        if !MEMORY_KEYS.contains(&key) && finding.text.contains(validation::POOL_SIZING_PHRASE) {
            continue;
        }
        warn(&finding.text);
    }
}

/// Set one setting and write the file back.
///
/// The engine parameters run through the shared semantic validation before
/// the file is written: an error-level finding refuses the write, and a
/// warning-level finding is written and reported after it.
///
/// # Errors
///
/// Returns an error when the key is unknown, the value does not fit, or the
/// validation refuses the settings the write would leave behind.
pub async fn set(config: &mut Config, key: &str, value: &str) -> AppResult<()> {
    let key = key.to_ascii_uppercase();
    let path = source_path();
    let (mut candidate, verdict) = validate_set(config, &key, value, &path)?;
    apply_set(&mut candidate, &key, value, &path).await?;
    report_warnings(&verdict, &key);
    *config = candidate;
    ok(&format!("{key} = {}", masked(&key, value)));
    hint("Next: apply it — restart the model: `xenon model restart`");
    Ok(())
}

/// The refusal text the validation reports: every finding, in check order.
fn refusal(verdict: &validation::Verdict) -> String {
    let findings = verdict
        .errors()
        .map(|finding| format!("  - {}", finding.text))
        .collect::<Vec<_>>()
        .join("\n");
    format!("the settings do not fit the machine or the model:\n{findings}")
}

/// The model and machine facts the validation reads beside the settings.
///
/// Every figure comes from an artifact: the native context from the weights
/// folder, the catalog, or the newest start log; the `YaRN` facts from the
/// author's flags page; the resident weights from the folder on disk or the
/// catalog page when the folder is not there; the host memory from the
/// machine. A fact no artifact names stays absent, and the validation skips
/// the check it belongs to.
#[must_use]
pub(crate) fn resolved_facts(config: &Config) -> validation::Facts {
    validation::Facts {
        native_context: engine_context::native_context(config),
        author_facts:   engine_context::author_facts(),
        weights_gib:    weights_gib(config),
        position_cost:  None,
        host_total_gib: gibibytes_f64(machine::memory().total)
    }
}

/// The resident size of the big model, in GiB, from the artifacts.
///
/// The folder on disk answers first — a deployment the user reshaped weighs
/// what it holds, not what the catalog published. A folder that is not there
/// falls back to the catalog page of the last used model, and a model the
/// catalog names no page for stays unknown.
#[must_use]
fn weights_gib(config: &Config) -> Option<f64> {
    let key = server::last_used_model()?;
    let dir = model_dir(key, config);
    if dir.exists() {
        let size = dir_size_recursive(&dir);
        return (size > 0).then(|| gibibytes_f64(size));
    }
    model_catalog::info(key.as_str()).map(|entry| entry.gib)
}

/// Validate one setting and write it without touching the rest of the file.
///
/// The existing file keeps every line the writer does not own: the key is
/// replaced in place, a new key is appended, and everything else — comments
/// included — survives. A file that does not exist yet is written whole,
/// because there is nothing to preserve.
///
/// # Arguments
///
/// * `config` — the configuration the setting is parsed into.
/// * `key` — the setting to change.
/// * `value` — the value to set.
/// * `path` — the settings file the change lands in.
///
/// # Errors
///
/// Returns an error when the key names no setting or the file write fails.
pub(crate) async fn apply_set(
    config: &mut Config,
    key: &str,
    value: &str,
    path: &std::path::Path
) -> AppResult<()> {
    let previous = fields::try_get_all(config, key);
    if !fields::try_set_all(config, key, value, &path.display().to_string())? {
        return Err(AppError::UnknownKey {
            key: key.to_string()
        });
    }
    config.source_path = Some(path.to_path_buf());
    if value.is_empty() && key == "HALOGEN_CACHE_DIR" && path.exists() {
        remove_config_key(path, key)?;
    } else if path.exists() {
        rewrite_config_key(path, key, value)?;
    } else {
        write_config(config)?;
    }
    if key == "HALOGEN_START_AT_BOOT" {
        reconcile_boot(config).await;
    }
    if let Some(warning) = fields::answer_change_warning(key, previous.as_deref(), value) {
        warn(&warning);
    }
    if matches!(key, "HALOGEN_CTX" | "HALOGEN_KV8")
        && previous.as_deref() != Some(value)
        && config
            .halogen_cache_dir
            .as_deref()
            .is_some_and(|dir| !dir.trim().is_empty())
    {
        warn(
            "The context or the KV format changes: the disk cache of the previous configuration \
             is not reused — conversations re-read on the next start, and the old state stays \
             for a switch back."
        );
    }
    Ok(())
}

/// Bring the boot unit in line with the setting.
///
/// # Arguments
///
/// * `config` — the configuration that holds the setting.
async fn reconcile_boot(config: &Config) {
    let result = if config.halogen_start_at_boot.unwrap_or(false) {
        autostart_enable_cmd().await
    } else {
        autostart_disable_cmd().await
    };
    if let Err(error) = result {
        warn(&format!(
            "The setting is saved but the boot unit did not change: {error}"
        ));
    }
}

/// Generate a new API key, write it everywhere, and restart the server.
///
/// # Errors
///
/// Returns an error when the new key cannot be written to the settings file.
pub async fn rotate_key(config: &mut Config) -> AppResult<()> {
    info("The server reads the API key when it starts. Rotating it restarts the server.");
    let key = generate_api_key()?;
    let path = source_path();
    let backup = rewrite_config_key(&path, "HALOGEN_API_KEY", &key)?;
    config.halogen_api_key = Some(key.clone());
    ok(&format!("New API key: {}", masked("HALOGEN_API_KEY", &key)));
    info(&format!(
        "The key is in {}. xenon backed up the old file to {}.",
        path.display(),
        backup.display()
    ));
    if settings_point_at_server() {
        let synced = match sync_claude_config(config) {
            Ok(_) => true,
            Err(_) => update_api_key(&key).unwrap_or(false)
        };
        if !synced {
            warn("xenon could not update Claude Code settings. Run `xenon integrations claude`.");
        }
    }
    match write_api_key(&key) {
        Ok(Some(file)) => ok(&format!(
            "The key is in {} — new shells pick it up.",
            file.display()
        )),
        Ok(None) => {
            info("This shell has no startup file xenon knows. Set HALOGEN_API_KEY in it by hand.");
        }
        Err(e) => warn(&format!(
            "xenon could not write the shell startup file: {e}"
        ))
    }
    match restart(config).await {
        Ok(()) => ok("The server is back and answers with the new key."),
        Err(e) => {
            warn(&format!("The restart failed: {e}"));
            hint("Start the model when ready: `xenon model use`");
        }
    }
    Ok(())
}

/// Mask the secrets so a list never prints them.
pub(crate) fn masked(key: &str, value: &str) -> String {
    if SECRET_MARKERS.iter().any(|marker| key.contains(marker)) && !value.is_empty() {
        return mask_secret(value);
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_masked_hides_secrets_only() {
        assert_eq!(masked("HALOGEN_API_KEY", "secret-value"), "secr...alue");
        assert_eq!(masked("HALOGEN_API_KEY", ""), "");
        assert_eq!(masked("HALOGEN_MODEL_ID", "visible-value"), "visible-value");
        assert_eq!(masked("HALOGEN_API_KEY", "short"), "*****");
    }
}

#[cfg(test)]
mod set_tests {
    use std::fs::{read_to_string, write};

    use super::*;

    #[tokio::test]
    async fn a_set_preserves_the_lines_the_writer_does_not_own() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("config.env");
        write(
            &path,
            "# machine settings\n\
             PORT=9999\n\
             HALOGEN_NGRAM_PREWARM=1\n\
             BIND_HOST=127.0.0.1\n"
        )
        .expect("seed file");
        let mut config = Config::default();
        apply_set(&mut config, "PORT", "8731", &path)
            .await
            .expect("set runs");
        let after = read_to_string(&path).expect("read back");
        assert!(after.contains("# machine settings"), "the comment survives");
        assert!(after.contains("PORT=8731"), "the key changes");
        assert!(
            after.contains("HALOGEN_NGRAM_PREWARM=1"),
            "the writer-unknown key survives"
        );
        assert!(
            after.contains("BIND_HOST=127.0.0.1"),
            "the other keys survive"
        );
    }

    /// A folder holding a config.env with one port line, and the file path.
    fn seeded_env() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let path = dir.path().join("config.env");
        write(&path, "PORT=9999\n").expect("seed file");
        (dir, path)
    }

    #[tokio::test]
    async fn a_new_key_is_appended_to_an_existing_file() {
        let (_dir, path) = seeded_env();
        let mut config = Config::default();
        apply_set(&mut config, "HALOGEN_KV8", "1", &path)
            .await
            .expect("set runs");
        let after = read_to_string(&path).expect("read back");
        assert!(after.contains("PORT=9999"));
        assert!(after.contains("HALOGEN_KV8=1"));
    }

    #[tokio::test]
    async fn an_unknown_key_is_refused_without_writing() {
        let (_dir, path) = seeded_env();
        let mut config = Config::default();
        let result = apply_set(&mut config, "NO_SUCH_KEY", "1", &path).await;
        assert!(result.is_err());
        assert_eq!(
            std::fs::read_to_string(&path).expect("read back"),
            "PORT=9999\n",
            "the file stays untouched"
        );
    }
}
