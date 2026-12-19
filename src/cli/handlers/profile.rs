// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the named profiles.

use crate::{
    cli::{
        args::ProfileCmd,
        output::{field, heading, hint, info, ok, scheme, warn}
    },
    error::AppResult,
    profile, profile_check, system
};

/// Run one profile command.
///
/// # Errors
///
/// Returns an error when the named profile is missing or cannot be parsed.
pub fn run(command: ProfileCmd) -> AppResult<()> {
    match command {
        ProfileCmd::List => {
            list();
            Ok(())
        }
        ProfileCmd::Show {
            name
        } => show(&name),
        ProfileCmd::Check {
            name
        } => check(&name),
        ProfileCmd::Use {
            name
        } => use_profile(&name),
        ProfileCmd::Unset => {
            unset();
            Ok(())
        }
    }
}

/// List the profiles and name the active one.
fn list() {
    let colors = scheme();
    let active = profile::active();
    heading(colors, "Profiles");
    println!();
    let found = profile::list();
    if found.is_empty() {
        info(&format!(
            "No profiles yet. Write one into {}",
            profile::profiles_dir().display()
        ));
        hint("The shape: a `[model]` section with the key, the memory, and an `npu` list.");
        return;
    }
    for entry in found {
        match entry {
            Ok((name, prof)) => {
                let marker = active.as_deref().is_some_and(|a| a == name);
                let mark = if marker { " ● active" } else { "" };
                let shape = prof
                    .model
                    .ctx
                    .map_or_else(String::new, |ctx| format!(" · ctx {ctx}"));
                field(
                    &format!("{name}{mark}"),
                    &format!("{}{}", prof.model.key, shape)
                );
            }
            Err((name, error)) => {
                warn(&format!("{name}: does not parse — {error}"));
            }
        }
    }
    if active.is_none() {
        println!();
        info("No profile is active; the next start uses the settings file.");
    }
}

/// Show one profile's settings.
fn show(name: &str) -> AppResult<()> {
    let prof = profile::load(name)?;
    let colors = scheme();
    heading(colors, &format!("Profile {name}"));
    println!();
    for (label, value) in profile::display(&prof) {
        field(label, &value);
    }
    if !prof.npu.models.is_empty() {
        field("NPU", &prof.npu.models.join(", "));
    }
    if let Some(dir) = &prof.cache_dir {
        field("Cache", dir);
    }
    Ok(())
}

/// Check one profile against this machine without starting anything.
fn check(name: &str) -> AppResult<()> {
    let prof = profile::load(name)?;
    let host_total =
        crate::weights::gibibytes_f64(system::report::detect_and_check(None).0.memory.total);
    let report = profile_check::check(&prof, host_total);
    let current = machine_settings();
    if let Some(hint) = crate::profile_check::cache_reset_hint(
        &prof,
        current.as_ref().and_then(|config| config.halogen_ctx),
        current.as_ref().and_then(|config| config.halogen_kv8),
        prof.cache_dir.as_deref().or_else(|| {
            current
                .as_ref()
                .and_then(|config| config.halogen_cache_dir.as_deref())
        })
    ) {
        warn(&hint);
    }

    let colors = scheme();
    heading(
        colors,
        &format!("Profile {name} — the machine has {host_total:.0} GiB")
    );
    println!();

    if let Some(budget) = report.budget {
        field("Weights", &format!("{:.1} GiB", budget.weights_gib));
        if let Some(pool) = budget.pool_gib {
            field("KV pool", &format!("{pool:.1} GiB"));
        } else {
            field("KV pool", "sized by the server");
        }
        field("Working", &format!("{:.1} GiB", budget.working_gib));
        if budget.npu_gib > 0.0 {
            field("NPU", &format!("{:.1} GiB", budget.npu_gib));
        }
        field("Reserve", "20 GiB");
        field("Host left", &format!("{:.1} GiB", budget.host_left_gib));
        println!();
    }

    let errors = report.errors().count();
    let warnings = report.warnings().count();
    for finding in &report.findings {
        match finding.level {
            profile_check::Level::Error => warn(&format!("✗ {}", finding.text)),
            profile_check::Level::Warning => warn(&finding.text)
        }
    }
    println!();
    if errors > 0 {
        warn(&format!("{errors} error(s), {warnings} warning(s)"));
        hint("Fix what is marked ✗; the upstream refuses these at start.");
    } else if warnings > 0 {
        ok(&format!("The profile fits; {warnings} warning(s) to read."));
    } else {
        ok("The profile fits with nothing to warn about.");
    }
    Ok(())
}

/// The machine's settings, when they exist.
///
/// The profile commands work without a configured machine; the cache hint is
/// the one check that reads them, and it stays silent when there is nothing
/// to read.
fn machine_settings() -> Option<crate::config::Config> {
    let path = crate::config::source_path();
    path.exists()
        .then(|| crate::config::Config::load_ignoring_unknown_keys(&path).ok())
        .flatten()
}

/// Point the next start at a profile.
fn use_profile(name: &str) -> AppResult<()> {
    profile::set_active(name)?;
    ok(&format!("{name} applies on the next model use or restart."));
    hint("The running server keeps its settings until then.");
    Ok(())
}

/// Clear the active profile.
fn unset() {
    profile::clear_active().unwrap_or_else(|error| warn(&error.to_string()));
    ok("The next start uses the settings file alone.");
}
