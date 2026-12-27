// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Unified config field handling — each field group provides static methods.
//!
//! A group is declared from one table by the `config_group!` macro: the
//! key, the value kind, and the field it maps to. A group whose arms need
//! logic beyond the standard helpers stays hand-written beside the generated
//! ones.

/// Declare one field group from a table of `key: kind => field` rows.
///
/// The generated group carries the same surface every group has always had —
/// `keys`, `set`, `get` — so the `GROUPS` table and the callers do not
/// change. The kinds are the value kinds the settings layer parses: `bool`,
/// `string`, `path`, and the integer and float widths.
macro_rules! config_group {
    (
        $(#[$meta:meta])*
        $name:ident {
            $( $key:literal : $kind:ident => $field:ident ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        pub struct $name;

        impl $name {
            /// The keys this group handles.
            #[must_use]
            pub const fn keys() -> &'static [&'static str] {
                &[$($key),+]
            }

            /// Set a field in this group.
            ///
            /// # Errors
            ///
            /// Returns an error when the value does not fit the key.
            pub fn set(
                config: &mut Config,
                key: &str,
                value: &str,
                path: &str
            ) -> $crate::error::AppResult<bool> {
                match key {
                    $(
                        $key => config_group!(@set $kind, config, $field, path, value, $key),
                    )+
                    _ => Ok(false)
                }
            }

            /// Get a field from this group.
            #[must_use]
            pub fn get(config: &Config, key: &str) -> Option<String> {
                match key {
                    $(
                        $key => config_group!(@get $kind, config, $field),
                    )+
                    _ => None
                }
            }
        }
    };
    (@set bool, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        set_bool(&mut $config.$field, $path, $value, $key)
    };
    (@set string, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        Ok(set_string(&mut $config.$field, $value))
    };
    (@set path, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        Ok(set_pathbuf(&mut $config.$field, $value))
    };
    (@set u8, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        set_number(&mut $config.$field, $path, $value, $key, "u8")
    };
    (@set u16, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        set_number(&mut $config.$field, $path, $value, $key, "u16")
    };
    (@set u32, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        set_number(&mut $config.$field, $path, $value, $key, "u32")
    };
    (@set u64, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        set_number(&mut $config.$field, $path, $value, $key, "u64")
    };
    (@set i32, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        set_number(&mut $config.$field, $path, $value, $key, "i32")
    };
    (@set i64, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        set_number(&mut $config.$field, $path, $value, $key, "i64")
    };
    (@set f64, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        set_number(&mut $config.$field, $path, $value, $key, "f64")
    };
    (@set number, $config:ident, $field:ident, $path:ident, $value:ident, $key:literal) => {
        set_number(&mut $config.$field, $path, $value, $key, "number")
    };
    (@get bool, $config:ident, $field:ident) => {
        bool_text(&$config.$field)
    };
    (@get string, $config:ident, $field:ident) => {
        string_text(&$config.$field)
    };
    (@get path, $config:ident, $field:ident) => {
        path_text(&$config.$field)
    };
    (@get u8, $config:ident, $field:ident) => {
        number_text(&$config.$field)
    };
    (@get u16, $config:ident, $field:ident) => {
        number_text(&$config.$field)
    };
    (@get u32, $config:ident, $field:ident) => {
        number_text(&$config.$field)
    };
    (@get u64, $config:ident, $field:ident) => {
        number_text(&$config.$field)
    };
    (@get i32, $config:ident, $field:ident) => {
        number_text(&$config.$field)
    };
    (@get i64, $config:ident, $field:ident) => {
        number_text(&$config.$field)
    };
    (@get f64, $config:ident, $field:ident) => {
        number_text(&$config.$field)
    };
    (@get number, $config:ident, $field:ident) => {
        number_text(&$config.$field)
    };
}

pub mod alias;
pub mod behavior;
pub mod cache;
pub mod context;
pub mod core;
pub mod disk;
pub mod image;
pub mod loom;
pub mod model;
pub mod network;
pub mod npu;
pub mod policy;
pub mod session;
pub mod speed;
pub mod stability;
pub mod thinking;
pub mod voice;
pub mod widget;

pub mod engine_env;

pub use engine_env::engine_env;

/// Keys that belong to xenon itself and never reach the container.
#[cfg(test)]
mod tests {
    use super::{
        answer_change_warning, engine_env, group::GROUPS, known, try_get_all, try_set_all
    };
    use crate::config::Config;

    #[test]
    fn a_key_the_table_owns_is_known_even_when_it_carries_no_value() {
        assert!(known("HALOGEN_CTX"), "the key the settings carry");
        assert!(known("PORT"), "a shorthand key belongs to its group");
        assert!(!known("NO_SUCH_KEY"));
        assert!(
            !known("halogen_ctx"),
            "the table holds the keys in the case the file writes them"
        );
    }

    #[test]
    fn every_key_has_one_owner() {
        let mut owned: Vec<&str> = Vec::new();
        let mut shared: Vec<&str> = Vec::new();
        for keys in GROUPS.iter().map(|group| (group.keys)()) {
            for key in keys {
                if owned.contains(key) && !shared.contains(key) {
                    shared.push(key);
                }
                owned.push(key);
            }
        }
        assert!(
            shared.is_empty(),
            "keys handled by two groups: {}",
            shared.join(", ")
        );
    }

    fn has(env: &[(String, String)], key: &str) -> bool {
        env.iter().any(|(k, _)| k == key)
    }

    #[test]
    fn a_configured_flag_reaches_the_container_env() {
        let config = Config {
            halogen_max_tok: Some(16384),
            ..Config::default()
        };
        assert!(
            engine_env(&config).contains(&("HALOGEN_MAX_TOK".to_string(), "16384".to_string()))
        );
    }

    #[test]
    fn booleans_normalize_to_engine_digits() {
        let config = Config {
            halogen_cache_lead: Some(true),
            halogen_cache_snap3: Some(false),
            halogen_enable_thinking: Some(false),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(env.contains(&("HALOGEN_CACHE_LEAD".to_string(), "1".to_string())));
        assert!(env.contains(&("HALOGEN_CACHE_SNAP3".to_string(), "0".to_string())));
        assert!(env.contains(&("HALOGEN_ENABLE_THINKING".to_string(), "0".to_string())));
    }

    #[test]
    fn xenon_only_keys_stay_out() {
        let config = Config {
            halogen_image: Some("ghcr.io/example:1".to_string()),
            halogen_notify: Some(false),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(!has(&env, "HALOGEN_IMAGE"));
        assert!(!has(&env, "HALOGEN_NOTIFY"));
    }

    #[test]
    fn host_path_keys_wait_for_mount_support() {
        let config = Config {
            halogen_cache_dir: Some("/cache".to_string()),
            halogen_record_dir: Some("/records".to_string()),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(!has(&env, "HALOGEN_CACHE_DIR"));
        assert!(!has(&env, "HALOGEN_RECORD_DIR"));
    }

    #[test]
    fn empty_and_unset_values_stay_out() {
        let config = Config {
            halogen_api_key: Some(String::new()),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(!has(&env, "HALOGEN_API_KEY"));
        assert!(!has(&env, "HALOGEN_MAX_TOK"));
    }

    #[test]
    fn a_false_vision_tower_stays_unset() {
        let config = Config {
            halogen_vision_tower: Some(false),
            ..Config::default()
        };
        assert!(!has(&engine_env(&config), "HALOGEN_VISION_TOWER"));
    }

    #[test]
    fn non_engine_keys_stay_out() {
        let config = Config {
            port: Some(9000),
            bind_host: Some("0.0.0.0".to_string()),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(!has(&env, "PORT"));
        assert!(!has(&env, "BIND_HOST"));
    }

    #[test]
    fn every_new_flag_round_trips_to_the_container_env() {
        let cases = [
            (
                "HALOGEN_CORS_ALLOW_ORIGINS",
                "https://example.com",
                "https://example.com"
            ),
            ("HALOGEN_CORS_ALLOW_HEADERS", "X-Test", "X-Test"),
            ("HALOGEN_SCHEMA_LENIENT", "1", "1"),
            ("HALOGEN_SCHEMA_INT_BOUNDS", "true", "1"),
            ("HALOGEN_TOOL_DEFER", "0", "0"),
            ("HALOGEN_THINK_PRESENCE_PENALTY", "0.5", "0.5"),
            ("HALOGEN_PROMPT_CACHE", "1", "1"),
            ("HALOGEN_CACHE_DISK_GIB", "64", "64"),
            ("HALOGEN_CACHE_PRUNE_OLD", "1", "1"),
            ("HALOGEN_PREFILL_CHUNK", "8192", "8192"),
            ("HALOGEN_PREFILL_KEEP_TRUNK", "on", "1"),
            ("HALOGEN_NGRAM_PREWARM", "1", "1"),
            ("HALOGEN_NGRAM_GATHER_THREADS", "32", "32"),
            ("HALOGEN_NPU_WITH_GPU", "0", "0"),
            ("HALOGEN_NPU_VERIFY", "1", "1"),
            ("HALOGEN_NPU_EMB_BATCH", "off", "0"),
            ("HALOGEN_AGENT_GUARD", "watch", "watch"),
            ("HALOGEN_NPU_QUEUE", "32", "32"),
            ("HALOGEN_NPU_RESTARTS", "5", "5"),
            ("HALOGEN_NPU_KILL_S", "900", "900"),
            ("HALOGEN_NPU_STALL_S", "120", "120"),
            ("HALOGEN_GPU_DEVICE", "first", "first"),
            ("HALOGEN_VERBOSE", "1", "1"),
            ("HALOGEN_STARTUP_PROGRESS", "1", "1"),
            ("HALOGEN_ENGINE_WAIT_S", "600", "600"),
            ("HALOGEN_ENGINE_WATCHDOG_S", "120", "120"),
            ("HALOGEN_ENGINE_WATCHDOG_DEFER_S", "300", "300"),
            ("HALOGEN_NEXT_TOKEN_S", "600", "600"),
            ("HALOGEN_WEIGHTS_LOCK", "1", "1"),
            ("HALOGEN_FLASH_PIN_TRUNK", "0", "0"),
            ("HALOGEN_FRAG_WARN_BLOCKS", "256", "256"),
            ("HALOGEN_FRAG_WARN_STALLS", "-1", "-1"),
            ("HALOGEN_DMALLOC_LOG", "2", "2"),
            ("HALOGEN_PREFILL_CANCEL", "0", "0"),
            ("HALOGEN_QSA_FORCE_SEL", "1", "1"),
            ("HALOGEN_FORK", "0", "0"),
            ("HALOGEN_FORK_HANDLES", "16", "16"),
            ("HALOGEN_FORK_TTL_S", "300", "300"),
            ("HALOGEN_FORK_GIB", "4", "4"),
            ("HALOGEN_FORK_MAP", "claude-code", "claude-code"),
            ("HALOGEN_LOOM_PRESET", "fast", "fast"),
            ("HALOGEN_LOOM_MODE", "native", "native"),
            ("HALOGEN_LOOM_SAMPLER", "0", "0")
        ];
        for (key, raw, expected) in cases {
            let mut config = Config::default();
            assert!(
                try_set_all(&mut config, key, raw, "test").unwrap(),
                "{key} has no owner"
            );
            let got = try_get_all(&config, key).unwrap_or_default();
            let got = match got.as_str() {
                "true" => "1",
                "false" => "0",
                other => other
            };
            assert_eq!(got, expected, "{key} did not round-trip");
            assert!(
                engine_env(&config).contains(&(key.to_string(), expected.to_string())),
                "{key} did not reach the container env"
            );
        }
    }

    #[test]
    fn every_answer_changing_key_warns() {
        let keys = [
            "HALOGEN_KV8",
            "HALOGEN_ROPE_YARN",
            "HALOGEN_INDEXER_BUDGET",
            "HALOGEN_COMPOSABLE_CONTEXT",
            "HALOGEN_COMPOSABLE_CONTEXT_FLOOR",
            "HALOGEN_COMPOSABLE_CONTEXT_BYTES"
        ];
        for key in keys {
            let warning = answer_change_warning(key, None, "1").expect("a warning");
            assert!(warning.contains(key), "the warning names {key}: {warning}");
            assert!(
                warning.to_ascii_lowercase().contains("answer"),
                "the warning says what {key} does to the answer: {warning}"
            );
        }
    }

    #[test]
    fn a_key_that_changes_no_answers_warns_nothing() {
        assert!(answer_change_warning("HALOGEN_PREFILL_CHUNK", None, "8192").is_none());
        assert!(
            answer_change_warning("HALOGEN_KV8", Some("true"), "true").is_none(),
            "a value that did not move earns no warning"
        );
    }
}

mod access;
mod group;

pub use access::{
    answer_change_warning, bool_text, number_text, parse_bool, parse_number, path_text, set_bool,
    set_number, set_pathbuf, set_string, string_text
};
pub use group::{all_keys, known, try_get_all, try_set_all};
