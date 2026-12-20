// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the named profiles.

use crate::{
    cli::{
        args::ProfileCmd,
        output::{field, heading, hint, info, ok, scheme, warn}
    },
    config::{Config, load_machine_settings},
    error::{AppError, AppResult},
    profile, profile_check,
    profile_check::{cache_reset_hint, position_cost},
    server,
    server::status::server_status,
    system,
    weights::gibibytes_f64
};

/// Run one profile command.
///
/// # Errors
///
/// Returns an error when the named profile is missing or cannot be parsed.
pub async fn run(command: ProfileCmd) -> AppResult<()> {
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
        } => check(&name).await,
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
async fn check(name: &str) -> AppResult<()> {
    let prof = profile::load(name)?;
    let host_total = gibibytes_f64(system::report::detect_and_check(None).0.memory.total);
    let report = profile_check::check(&prof, host_total);
    let current = load_machine_settings();
    if let Some(hint) = cache_reset_hint(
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
    if let Some(budget) = &report.budget
        && let Some(computed_pool) = budget.pool_gib
        && let Ok(active_pool) = query_live_pool(&prof).await
    {
        let divergence = ((active_pool - computed_pool).abs() / computed_pool) * 100.0;
        if divergence > 5.0 {
            warn(&format!(
                "Pool divergence: profile computes {computed_pool:.1} GiB, server uses {active_pool:.1} GiB ({divergence:.0}% diff) — the upstream lowered the pool to fit"
            ));
        } else if divergence > 0.0 {
            info(&format!(
                "Pool matches: profile {computed_pool:.1} GiB, server {active_pool:.1} GiB ({divergence:.0}% diff)"
            ));
        }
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

async fn query_live_pool(prof: &profile::Profile) -> AppResult<f64> {
    let config = Config::default();
    if !server::server_running() {
        return Err(AppError::Generic {
            message: "server not running".to_string()
        });
    }
    let status = server_status(&config).await?;
    let Some(active_positions) = status.kv_pool_positions else {
        return Err(AppError::Generic {
            message: "health endpoint does not report kv_pool_positions".to_string()
        });
    };
    let cost_kib = if prof.model.kv8 == Some(true) {
        position_cost(
            prof.model
                .key
                .parse()
                .unwrap_or(crate::registry::models::ModelKey::Qwen4_35B)
        )
        .kv8
    } else {
        position_cost(
            prof.model
                .key
                .parse()
                .unwrap_or(crate::registry::models::ModelKey::Qwen4_35B)
        )
        .normal
    };
    let kib = cost_kib.unwrap_or(25.0);
    let positions = f64::from(u32::try_from(active_positions).unwrap_or(u32::MAX));
    Ok(positions * kib / (1024.0 * 1024.0))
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
    if let Err(error) = profile::clear_active() {
        warn(&error.to_string());
    }
    ok("The next start uses the settings file alone.");
}
