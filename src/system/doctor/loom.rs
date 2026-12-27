// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The doctor's check of the slots a Loom program serves at once.

use super::check::Check;
use crate::{
    config::Config,
    weights::{PackageKind, loom_package_dir, loom_package_kind}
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

#[cfg(test)]
mod tests {
    use std::{fs::write, path::Path};

    use super::check_loom_slots;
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
}
