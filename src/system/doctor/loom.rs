// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The doctor's checks of a Loom program: the slots it serves at once and
//! the request fields it refuses.

use super::check::Check;
use crate::{
    config::Config,
    weights::{PackageKind, RefusedField, loom_package_dir, loom_package_kind, package_refusals}
};

/// Check the slots a text Loom program serves at once.
///
/// `HALOGEN_KV_SLOTS` is the most requests the program serves at once; it is
/// not the context length. Native mode needs at least two of them: with
/// `HALOGEN_KV_SLOTS=1`, or a package preset with one row, every chat
/// request is refused with a 400. The preset rows are the package's own and
/// are not read here, so the check warns on the shaped setting and names
/// the preset case in the warning.
#[must_use]
pub fn check_loom_slots(config: Option<&Config>) -> Check {
    let Some(config) = config else {
        return Check::ok(
            "Loom program",
            "no settings loaded — the program is not checked"
        );
    };
    let Some(package) = loom_package_dir(config) else {
        return Check::ok(
            "Loom program",
            "no Loom package is configured — the slots are the engine's own"
        );
    };
    if loom_package_kind(&package) != Some(PackageKind::Text) {
        return Check::ok(
            "Loom program",
            "the package is not a text program — the chat slots do not apply"
        );
    }
    match config.halogen_kv_slots {
        Some(1) if config.halogen_loom_mode.as_deref() != Some("token") => Check::warn(
            "Loom program",
            "HALOGEN_KV_SLOTS=1 — a text program in native mode needs at least two slots: every chat request is refused with a 400, and a one-row package preset behaves the same. Raise it: `xenon config set HALOGEN_KV_SLOTS 2`"
        ),
        Some(1) => Check::ok(
            "Loom program",
            "HALOGEN_LOOM_MODE=token keeps halogen's own path — one slot serves the chat requests"
        ),
        Some(slots) => Check::ok(
            "Loom program",
            format!("HALOGEN_KV_SLOTS={slots} — the program serves {slots} requests at once")
        ),
        None => Check::ok(
            "Loom program",
            "HALOGEN_KV_SLOTS is not written — the package's preset sets the rows"
        )
    }
}

/// Check the request fields a Loom package refuses.
///
/// A field the package would drop silently is refused with a 400 that names
/// the field, so the user hears of it before a request fails. The check
/// names the refusals the package's own artifacts carry — the chat block's
/// tool and thinking settings, the declared sampling options, and the
/// sampler knob — plus the unconditional one: the program's logits export
/// is off, so `logprobs` and `top_logprobs` refuse on every package.
#[must_use]
pub fn check_loom_refusals(config: Option<&Config>) -> Check {
    let Some(config) = config else {
        return Check::ok(
            "Loom refusals",
            "no settings loaded — the refusals are not checked"
        );
    };
    let Some(package) = loom_package_dir(config) else {
        return Check::ok(
            "Loom refusals",
            "no Loom package is configured — the refusals do not apply"
        );
    };
    if loom_package_kind(&package) != Some(PackageKind::Text) {
        return Check::ok(
            "Loom refusals",
            "the package is not a text program — the chat refusals do not apply"
        );
    }
    if config.halogen_loom_mode.as_deref() == Some("token") {
        return Check::ok(
            "Loom refusals",
            "HALOGEN_LOOM_MODE=token keeps halogen's own path — the chat refusals do not apply"
        );
    }
    let refused = package_refusals(&package, config);
    let mut parts: Vec<String> = Vec::new();
    for field in &refused {
        let (what, why) = match field {
            RefusedField::Tools => ("tools", "its chat format has no tool calls"),
            RefusedField::ReasoningNone => ("reasoning none", "the package always thinks"),
            RefusedField::Penalties => (
                "penalties and logit_bias",
                "HALOGEN_LOOM_SAMPLER=0 keeps the overlay off"
            ),
            RefusedField::MinP => ("min_p", "the package declares none and the overlay is off"),
            RefusedField::Logprobs => (
                "logprobs and top_logprobs",
                "the program's logits export is off"
            )
        };
        parts.push(format!("{what} ({why})"));
    }
    let mut detail = format!(
        "the server refuses these request fields with a 400: {}.",
        parts.join(", ")
    );
    if refused.contains(&RefusedField::Penalties) || refused.contains(&RefusedField::MinP) {
        detail.push_str(
            " The sampler knob answers it: `xenon config set HALOGEN_LOOM_SAMPLER true`."
        );
    }
    Check::warn("Loom refusals", detail)
}

/// Check the cache folder a Loom program saves into.
///
/// `HALOGEN_CACHE_DIR` names a mounted folder the program's saves land in,
/// so a conversation picks up where it was after a restart. The check warns
/// on the folder the settings name: the saves run large, and restoring one
/// briefly holds up other requests. `HALOGEN_CACHE_DISK_GIB` bounds the
/// folder and `HALOGEN_CACHE_PRUNE_OLD` removes the folders of the older
/// versions and presets at startup.
///
/// The size figure is the example the docs carry for Qwen3 4B, named as
/// such: a program's own save size is its author's, and no constant here
/// claims one.
#[must_use]
pub fn check_loom_cache(config: Option<&Config>) -> Check {
    let Some(config) = config else {
        return Check::ok(
            "Loom cache",
            "no settings loaded — the cache folder is not checked"
        );
    };
    if loom_package_dir(config).is_none() {
        return Check::ok(
            "Loom cache",
            "no Loom package is configured — the cache folder is not checked"
        );
    }
    let Some(dir) = config
        .halogen_cache_dir
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
    else {
        return Check::ok(
            "Loom cache",
            "off — the program's cache lives in memory only"
        );
    };
    let bound = match config.halogen_cache_disk_gib {
        Some(0) => "no bound".to_string(),
        Some(gib) => format!("{gib} GiB"),
        None => "the default 64 GiB".to_string()
    };
    let mut detail = format!(
        "the program's saves land in {dir}, and the folder is bounded at {bound}. They run large — the docs read about 170 KB a token on Qwen3 4B — and restoring one briefly holds up other requests"
    );
    if config.halogen_cache_prune_old == Some(true) {
        detail.push_str(
            ". HALOGEN_CACHE_PRUNE_OLD removes the folders of the older versions and presets at startup — set it only when no other server shares the folder"
        );
    }
    Check::warn("Loom cache", detail)
}

#[cfg(test)]
mod tests {
    use std::{fs::write, path::Path};

    use super::{check_loom_cache, check_loom_refusals, check_loom_slots};
    use crate::{config::Config, system::doctor::Level};

    /// A package folder whose single service carries the kind given.
    fn package_of_kind(kind: &str) -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(
            dir.path().join("model.json"),
            format!(
                r#"{{"model": {{"id": "pkg"}}, "services": {{"main": {{"kind": "{kind}"}}}}}}"#
            )
        )
        .expect("the manifest");
        dir
    }

    /// A configuration serving the package folder with the slots and mode
    /// given.
    fn config_with(package: &Path, slots: Option<u32>, mode: Option<&str>) -> Config {
        Config {
            halogen_checkpoint: Some(package.display().to_string()),
            halogen_kv_slots: slots,
            halogen_loom_mode: mode.map(str::to_string),
            ..Config::default()
        }
    }

    #[test]
    fn one_slot_on_a_text_package_warns_that_the_chat_requests_are_refused() {
        let dir = package_of_kind("text");
        let config = config_with(dir.path(), Some(1), None);
        let check = check_loom_slots(Some(&config));
        assert_eq!(check.level, Level::Warn);
        assert!(
            check.detail.contains("HALOGEN_KV_SLOTS=1"),
            "{}",
            check.detail
        );
        assert!(check.detail.contains("400"), "{}", check.detail);
        assert!(
            check.detail.contains("xenon config set HALOGEN_KV_SLOTS 2"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn one_slot_in_token_mode_does_not_warn() {
        let dir = package_of_kind("text");
        let config = config_with(dir.path(), Some(1), Some("token"));
        let check = check_loom_slots(Some(&config));
        assert_eq!(check.level, Level::Ok);
        assert!(check.detail.contains("HALOGEN_LOOM_MODE=token"));
    }

    #[test]
    fn two_slots_on_a_text_package_do_not_warn() {
        let dir = package_of_kind("text");
        let config = config_with(dir.path(), Some(2), None);
        let check = check_loom_slots(Some(&config));
        assert_eq!(check.level, Level::Ok);
        assert!(check.detail.contains("HALOGEN_KV_SLOTS=2"));
    }

    #[test]
    fn unset_slots_name_the_preset_and_do_not_warn() {
        let dir = package_of_kind("text");
        let config = config_with(dir.path(), None, None);
        let check = check_loom_slots(Some(&config));
        assert_eq!(check.level, Level::Ok);
        assert!(check.detail.contains("preset"), "{}", check.detail);
    }

    #[test]
    fn a_package_of_another_kind_does_not_warn() {
        let dir = package_of_kind("speech");
        let config = config_with(dir.path(), Some(1), None);
        assert_eq!(check_loom_slots(Some(&config)).level, Level::Ok);
    }

    #[test]
    fn no_package_does_not_warn() {
        let config = Config::default();
        assert_eq!(check_loom_slots(Some(&config)).level, Level::Ok);
    }

    #[test]
    fn no_settings_does_not_warn() {
        assert_eq!(check_loom_slots(None).level, Level::Ok);
    }

    /// A text package folder holding the chat block given beside the
    /// manifest.
    fn text_package_with_chat(chat: &str) -> tempfile::TempDir {
        let dir = package_of_kind("text");
        write(dir.path().join("llm_config.json"), chat).expect("the chat block");
        dir
    }

    #[test]
    fn a_text_package_warns_on_the_unconditional_logprobs_refusal() {
        let dir = package_of_kind("text");
        let config = config_with(dir.path(), None, None);
        let check = check_loom_refusals(Some(&config));
        assert_eq!(check.level, Level::Warn);
        assert!(
            check.detail.contains("logprobs and top_logprobs"),
            "{}",
            check.detail
        );
        assert!(check.detail.contains("400"), "{}", check.detail);
        assert!(
            !check.detail.contains("HALOGEN_LOOM_SAMPLER"),
            "the sampler knob is not off: {}",
            check.detail
        );
    }

    #[test]
    fn a_package_without_tool_calls_and_always_thinking_names_both_refusals() {
        let dir =
            text_package_with_chat(r#"{"chat": {"call_format": "none", "thinking": "always"}}"#);
        let config = config_with(dir.path(), None, None);
        let check = check_loom_refusals(Some(&config));
        assert_eq!(check.level, Level::Warn);
        assert!(check.detail.contains("tools"), "{}", check.detail);
        assert!(check.detail.contains("no tool calls"), "{}", check.detail);
        assert!(check.detail.contains("reasoning none"), "{}", check.detail);
        assert!(check.detail.contains("always thinks"), "{}", check.detail);
    }

    #[test]
    fn the_sampler_knob_off_names_the_controls_and_the_setting_that_answers() {
        let dir = package_of_kind("text");
        let mut config = config_with(dir.path(), None, None);
        config.halogen_loom_sampler = Some(false);
        let check = check_loom_refusals(Some(&config));
        assert_eq!(check.level, Level::Warn);
        assert!(
            check.detail.contains("penalties and logit_bias"),
            "{}",
            check.detail
        );
        assert!(check.detail.contains("min_p"), "{}", check.detail);
        assert!(
            check
                .detail
                .contains("xenon config set HALOGEN_LOOM_SAMPLER true"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_declared_min_p_is_not_refused_with_the_overlay_off() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(
            dir.path().join("model.json"),
            r#"{"model": {"id": "pkg"}, "services": {"main": {"kind": "text"}}, "presets": {"default": {"options": {"sampling": {"min_p": {}}}}}}"#
        )
        .expect("the manifest");
        let mut config = config_with(dir.path(), None, None);
        config.halogen_loom_sampler = Some(false);
        let check = check_loom_refusals(Some(&config));
        assert!(
            check.detail.contains("penalties and logit_bias"),
            "{}",
            check.detail
        );
        assert!(!check.detail.contains("min_p"), "{}", check.detail);
    }

    #[test]
    fn token_mode_keeps_halogens_own_path_and_does_not_warn() {
        let dir = package_of_kind("text");
        let config = config_with(dir.path(), None, Some("token"));
        let check = check_loom_refusals(Some(&config));
        assert_eq!(check.level, Level::Ok);
        assert!(
            check.detail.contains("HALOGEN_LOOM_MODE=token"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_package_of_another_kind_does_not_warn_on_refusals() {
        let dir = package_of_kind("speech");
        let config = config_with(dir.path(), None, None);
        assert_eq!(check_loom_refusals(Some(&config)).level, Level::Ok);
    }

    #[test]
    fn no_package_does_not_warn_on_refusals() {
        let config = Config::default();
        assert_eq!(check_loom_refusals(Some(&config)).level, Level::Ok);
    }

    #[test]
    fn no_settings_does_not_warn_on_refusals() {
        assert_eq!(check_loom_refusals(None).level, Level::Ok);
    }

    /// A configuration serving the package folder with the cache folder
    /// given.
    fn config_with_cache(package: &Path, dir: Option<&str>) -> Config {
        Config {
            halogen_cache_dir: dir.map(str::to_string),
            ..config_with(package, None, None)
        }
    }

    #[test]
    fn a_cache_folder_on_a_package_warns_on_the_saves() {
        let dir = package_of_kind("text");
        let config = config_with_cache(dir.path(), Some("/home/ra/models/cache"));
        let check = check_loom_cache(Some(&config));
        assert_eq!(check.level, Level::Warn);
        assert!(
            check.detail.contains("/home/ra/models/cache"),
            "{}",
            check.detail
        );
        assert!(
            check.detail.contains("64 GiB"),
            "the default bound is named: {}",
            check.detail
        );
        assert!(check.detail.contains("170 KB a token"), "{}", check.detail);
        assert!(
            check.detail.contains("Qwen3 4B"),
            "the figure is named as the docs' example: {}",
            check.detail
        );
        assert!(
            check.detail.contains("holds up other requests"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_shaped_bound_and_an_unbounded_one_are_each_named() {
        let dir = package_of_kind("text");
        let mut config = config_with_cache(dir.path(), Some("/cache"));
        config.halogen_cache_disk_gib = Some(128);
        assert!(check_loom_cache(Some(&config)).detail.contains("128 GiB"));
        config.halogen_cache_disk_gib = Some(0);
        assert!(check_loom_cache(Some(&config)).detail.contains("no bound"));
    }

    #[test]
    fn prune_on_names_what_it_removes_and_the_folder_it_shares() {
        let dir = package_of_kind("text");
        let mut config = config_with_cache(dir.path(), Some("/cache"));
        config.halogen_cache_prune_old = Some(true);
        let check = check_loom_cache(Some(&config));
        assert!(
            check.detail.contains("HALOGEN_CACHE_PRUNE_OLD"),
            "{}",
            check.detail
        );
        assert!(
            check.detail.contains("no other server shares the folder"),
            "{}",
            check.detail
        );
        config.halogen_cache_prune_old = Some(false);
        assert!(
            !check_loom_cache(Some(&config))
                .detail
                .contains("HALOGEN_CACHE_PRUNE_OLD"),
            "a prune that stays off earns no warning"
        );
    }

    #[test]
    fn a_package_of_another_kind_still_warns_on_the_folder() {
        let dir = package_of_kind("speech");
        let config = config_with_cache(dir.path(), Some("/cache"));
        assert_eq!(
            check_loom_cache(Some(&config)).level,
            Level::Warn,
            "the folder holds the saves of whichever program runs"
        );
    }

    #[test]
    fn a_package_without_a_cache_folder_does_not_warn() {
        let dir = package_of_kind("text");
        let check = check_loom_cache(Some(&config_with_cache(dir.path(), None)));
        assert_eq!(check.level, Level::Ok);
        assert!(check.detail.contains("memory only"), "{}", check.detail);
        let blank = Config {
            halogen_cache_dir: Some(String::new()),
            ..config_with_cache(dir.path(), None)
        };
        assert_eq!(check_loom_cache(Some(&blank)).level, Level::Ok);
    }

    #[test]
    fn no_package_does_not_warn_on_the_cache_folder() {
        let config = Config {
            halogen_cache_dir: Some("/cache".to_string()),
            ..Config::default()
        };
        assert_eq!(check_loom_cache(Some(&config)).level, Level::Ok);
        assert_eq!(check_loom_cache(None).level, Level::Ok);
    }
}
