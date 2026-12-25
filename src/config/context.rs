// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The context and KV settings against the weights author's own facts.

use std::fs::{read_dir, read_to_string};

use crate::{
    cli::{handlers::config::apply_set, output::info},
    config::{Config, source_path},
    error::AppResult,
    knowledge::knowledge_dir,
    registry::{ModelRegistry, held_context},
    server::{last_used_model, log_dir}
};

/// What the context settings ask for that the model cannot give.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextFault {
    /// `HALOGEN_CTX` goes past the native length without the author's `YaRN`.
    PastNative {
        /// The configured context.
        ctx:    u64,
        /// The length the model holds natively.
        native: u64
    },
    /// The resident KV pool cannot hold one full-length request.
    PoolBelowContext {
        /// The configured context.
        ctx:  u64,
        /// The configured pool.
        pool: u64
    },
    /// The prefill arena was raised to the model's whole native context.
    MaxTokTooHigh {
        /// The configured prefill chunk.
        max_tok: u32,
        /// The length the model holds natively.
        native:  u64
    }
}

/// The static `YaRN` configurations the weights author documents in `FLAGS.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorFacts {
    /// The native context the author names.
    pub native:  u64,
    /// The largest context the author allows with static `YaRN`.
    pub max_ctx: u64,
    /// Documented pairs of context target and `YaRN` factor.
    pub factors: Vec<(u64, u32)>
}

impl AuthorFacts {
    /// Whether the author documents this exact factor for this context.
    #[must_use]
    pub fn permits(&self, ctx: u64, yarn: Option<u32>) -> bool {
        let Some(yarn) = yarn else {
            return false;
        };
        if ctx > self.max_ctx || ctx > self.native.saturating_mul(u64::from(yarn)) {
            return false;
        }
        self.factors
            .iter()
            .any(|(target, factor)| *factor == yarn && ctx <= *target)
    }
}

/// Parse the `HALOGEN_ROPE_YARN` row of the author's `FLAGS.md`.
///
/// # Arguments
///
/// * `flags` — the text of the official flags page.
///
/// # Returns
///
/// The native length and the documented `YaRN` pairs, or `None` when the row
/// carries no parseable facts.
#[must_use]
pub fn parse_author_facts(flags: &str) -> Option<AuthorFacts> {
    let row = flags
        .lines()
        .find(|line| line.starts_with("| `HALOGEN_ROPE_YARN`"))?;
    let native = number_after(row, "past the native ")?;
    let max_ctx = number_after(row, "up to ")?;
    let inside = row.split_once("static YaRN factor (")?.1.split_once(')')?.0;
    let mut factors = Vec::new();
    for pair in inside.split(", ") {
        let Some((factor, target)) = pair.split_once(" for ") else {
            continue;
        };
        let factor = digits(factor).parse::<u32>().ok()?;
        let target = parse_target(target)?;
        factors.push((target, factor));
    }
    (!factors.is_empty()).then_some(AuthorFacts {
        native,
        max_ctx,
        factors
    })
}

/// Parse a number with commas or a `M` suffix from official prose.
fn parse_target(text: &str) -> Option<u64> {
    let text = text.trim().trim_matches('`').trim_end_matches('.');
    if let Some(millions) = text.strip_suffix('M') {
        return digits(millions)
            .parse::<u64>()
            .ok()
            .map(|n| n * 1024 * 1024);
    }
    digits(text).parse().ok()
}

/// The first run of digits and commas after a marker.
fn number_after(text: &str, marker: &str) -> Option<u64> {
    digits(text.split_once(marker)?.1).parse().ok()
}

/// The first run of digits and thousands separators in a fragment.
fn digits(text: &str) -> String {
    text.trim_start_matches(|c: char| !c.is_ascii_digit())
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(char::is_ascii_digit)
        .collect()
}

/// The author's `YaRN` facts from the local copy of the official docs.
#[must_use]
pub fn author_facts() -> Option<AuthorFacts> {
    let text = read_to_string(knowledge_dir().join("FLAGS.md")).ok()?;
    parse_author_facts(&text)
}

/// The native context of the model the next start runs with.
///
/// The last used model's weights or the catalog answers first. When no model
/// is selected, the newest startup log carries the engine's own statement of
/// the native length, so an NPU-only start is judged by the same facts.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
///
/// # Returns
///
/// The native context in positions, or `None` when no artifact names it.
#[must_use]
pub fn native_context(config: &Config) -> Option<u64> {
    if let Some(key) = last_used_model()
        && let Some(ctx) = held_context(&ModelRegistry::from_key(key), config)
    {
        return Some(ctx);
    }
    newest_start_log().as_deref().and_then(engine_native)
}

/// The native length the engine printed in its own startup log.
fn engine_native(log: &str) -> Option<u64> {
    log.lines().find_map(|line| {
        let after = line.split_once("is past the native ")?;
        let num = digits(after.1).parse().ok()?;
        Some(num)
    })
}

/// The text of the newest start or serve log, capped at its last 64 KiB.
fn newest_start_log() -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut newest: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for entry in read_dir(log_dir()).ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("serve-") && !name.starts_with("start-") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if newest.as_ref().is_none_or(|(time, _)| modified > *time) {
            newest = Some((modified, entry.path()));
        }
    }
    let path = newest?.1;
    let mut file = std::fs::File::open(path).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(64 * 1024);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The first setting that would stop or degrade the next start.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
///
/// # Returns
///
/// The fault the doctor reports, or `None` when the settings fit.
#[must_use]
pub fn diagnose(config: &Config) -> Option<ContextFault> {
    diagnose_with_facts(config, native_context(config), author_facts().as_ref())
}

/// The first fault against the model's native length and the author's facts.
///
/// `YaRN` is accepted only when the weights author documents that factor for
/// the requested context; a setting the user typed alone is never enough.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `native` — the native length the model holds, when an artifact names it.
/// * `facts` — the `YaRN` configurations the author documents, when known.
///
/// # Returns
///
/// The fault, or `None` when the settings fit or the length is unknown.
#[must_use]
pub fn diagnose_with_facts(
    config: &Config,
    native: Option<u64>,
    facts: Option<&AuthorFacts>
) -> Option<ContextFault> {
    let ctx = config.halogen_ctx?;
    let native = native?;
    let yarn = config.halogen_rope_yarn;
    let author_allows =
        facts.is_some_and(|facts| facts.native == native && facts.permits(ctx, yarn));
    if ctx > native && !author_allows {
        return Some(ContextFault::PastNative {
            ctx,
            native
        });
    }
    if let Some(pool) = config.halogen_kv_pool_positions
        && pool < ctx
    {
        return Some(ContextFault::PoolBelowContext {
            ctx,
            pool
        });
    }
    if let Some(max_tok) = config.halogen_max_tok
        && u64::from(max_tok) >= native
    {
        return Some(ContextFault::MaxTokTooHigh {
            max_tok,
            native
        });
    }
    None
}

/// Lower an impossible `HALOGEN_CTX` and write the repaired setting back.
///
/// A context past the native length without a `YaRN` configuration documented
/// by the author stops the server before it serves anything. The repair clamps
/// it to the native length and to the configured KV pool, whichever is smaller.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
///
/// # Returns
///
/// The configuration the start runs with.
///
/// # Errors
///
/// Returns an error when the settings file cannot be written.
pub async fn heal_context(config: &Config) -> AppResult<Config> {
    let Some(ContextFault::PastNative {
        ctx,
        native
    }) = diagnose(config)
    else {
        return Ok(config.clone());
    };
    let target = config
        .halogen_kv_pool_positions
        .map_or(native, |pool| native.min(pool));
    let mut healed = config.clone();
    apply_set(
        &mut healed,
        "HALOGEN_CTX",
        &target.to_string(),
        &source_path()
    )
    .await?;
    tracing::info!(
        ctx = ctx,
        native = native,
        target = target,
        "the context heals against the weights author's facts"
    );
    info(&format!(
        "HALOGEN_CTX={ctx} goes past the native {native} without static YaRN from the weights author; set it to {target} so the server starts."
    ));
    Ok(healed)
}

#[cfg(test)]
mod tests {
    use super::{
        AuthorFacts, ContextFault, diagnose_with_facts, engine_native, parse_author_facts
    };
    use crate::config::Config;

    const FLAGS_ROW: &str = "| `HALOGEN_ROPE_YARN` | *(unset)* | Contexts past the native 262,144, up to 1,048,576. Set it to the model card's static YaRN factor (`4` for 1M, `2` for 524,288) together with a larger `HALOGEN_CTX`; the server refuses a context past 262,144 without it, and past 262,144 x factor with it. |";

    fn config(ctx: Option<u64>, pool: Option<u64>, yarn: Option<u32>) -> Config {
        Config {
            halogen_ctx: ctx,
            halogen_kv_pool_positions: pool,
            halogen_rope_yarn: yarn,
            ..Config::default()
        }
    }

    fn facts() -> AuthorFacts {
        parse_author_facts(FLAGS_ROW).unwrap()
    }

    #[test]
    fn the_author_row_parses_the_native_and_the_documented_factors() {
        let facts = facts();
        assert_eq!(facts.native, 262_144);
        assert_eq!(facts.max_ctx, 1_048_576);
        assert_eq!(facts.factors, vec![(1_048_576, 4), (524_288, 2)]);
    }

    #[test]
    fn the_engine_line_names_the_native_length() {
        let log = "stderr F halogen: context 1048576 is past the native 262144: HALOGEN_MAX_TOK 32768 is capped\n";
        assert_eq!(engine_native(log), Some(262_144));
        assert_eq!(engine_native("nothing here"), None);
    }

    #[test]
    fn a_context_past_the_native_length_without_yarn_is_a_fault() {
        let config = config(Some(1_048_576), Some(262_144), None);
        assert_eq!(
            diagnose_with_facts(&config, Some(262_144), Some(&facts())),
            Some(ContextFault::PastNative {
                ctx:    1_048_576,
                native: 262_144
            })
        );
    }

    #[test]
    fn the_author_factor_allows_the_context_it_documents() {
        let config = config(Some(1_048_576), Some(1_048_576), Some(4));
        assert_eq!(
            diagnose_with_facts(&config, Some(262_144), Some(&facts())),
            None
        );
    }

    #[test]
    fn a_user_factor_the_author_does_not_document_is_refused() {
        let config = config(Some(1_048_576), Some(1_048_576), Some(9));
        assert_eq!(
            diagnose_with_facts(&config, Some(262_144), Some(&facts())),
            Some(ContextFault::PastNative {
                ctx:    1_048_576,
                native: 262_144
            })
        );
    }

    #[test]
    fn yarn_is_not_assumed_for_a_model_with_its_own_native_context() {
        let fitting = config(Some(1_048_576), Some(1_048_576), Some(4));
        assert_eq!(
            diagnose_with_facts(&fitting, Some(1_048_576), Some(&facts())),
            None
        );
        let past = config(Some(2_097_152), Some(2_097_152), Some(4));
        assert_eq!(
            diagnose_with_facts(&past, Some(1_048_576), Some(&facts())),
            Some(ContextFault::PastNative {
                ctx:    2_097_152,
                native: 1_048_576
            })
        );
    }

    #[test]
    fn a_short_pool_is_a_separate_fault() {
        let config = config(Some(262_144), Some(131_072), None);
        assert_eq!(
            diagnose_with_facts(&config, Some(262_144), Some(&facts())),
            Some(ContextFault::PoolBelowContext {
                ctx:  262_144,
                pool: 131_072
            })
        );
    }

    #[test]
    fn an_unknown_native_length_names_no_fault() {
        let config = config(Some(1_048_576), Some(262_144), None);
        assert_eq!(diagnose_with_facts(&config, None, Some(&facts())), None);
    }
}
