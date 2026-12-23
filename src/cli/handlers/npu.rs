// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Printing the NPU sidecar commands: status, list, check, fetch, probe, host.

use crate::{
    cli::{
        args::{AutostartAction, NpuCommand},
        output::{ColorScheme, field, heading, info, ok, scheme, warn},
        spinner::Spinner
    },
    config::Config,
    error::{AppError, AppResult},
    npu::{
        AutostartEnableOutcome, AutostartState, FirmwareState, InstallNote, IommuState,
        ProbeOutcome, autostart_disable, autostart_enable, autostart_status, check_npu_models,
        checked_on_disk, configured_npu_ids, fetch_npu_models, host_check, host_install,
        load_manifest, probe_npu_models, stop_model
    },
    registry::npu::{ModelCheckResult, NpuDevice},
    server::{npu_serve::serve_npu, resident_sidecars, server_answers},
    system::check::{PARAM_IOMMU, PARAM_IOMMU_OFF}
};

/// Execute one NPU command.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn execute_npu(config: &Config, cmd: NpuCommand) -> AppResult<()> {
    match cmd {
        NpuCommand::Status => npu_status(config).await,
        NpuCommand::List => list_npu_models(config).await,
        NpuCommand::Check {
            ids
        } => check_cmd(config, &ids).await,
        NpuCommand::Update {
            ids
        } => fetch_cmd(config, &ids).await,
        NpuCommand::Probe => probe_cmd(config).await,
        NpuCommand::HostCheck => host_check_cmd(config).await,
        NpuCommand::HostInstall => host_install_cmd().await,
        NpuCommand::Serve => serve_npu(config).await,
        NpuCommand::Stop {
            model
        } => stop_model(config, &model).await,
        NpuCommand::Autostart {
            action
        } => match action {
            AutostartAction::On => autostart_enable_cmd().await,
            AutostartAction::Off => autostart_disable_cmd().await,
            AutostartAction::Status => autostart_status_cmd().await
        }
    }
}

/// Show what the login autostart unit does.
async fn autostart_status_cmd() -> AppResult<()> {
    heading(scheme(), "Autostart — the server at login");
    match autostart_status().await? {
        AutostartState::Off => field(
            "Autostart",
            "off — start it yourself after a boot: `xenon start`"
        ),
        AutostartState::StaleTarget(target) => {
            field(
                "Autostart",
                &format!("on, but it starts {target}, which is not there anymore")
            );
            info("Rewrite it: `xenon model npu autostart on`");
        }
        AutostartState::NoSystemd => field(
            "Autostart",
            "the unit is there, but this machine has no user systemd"
        ),
        AutostartState::Enabled => field("Autostart", "on — the server starts at login"),
        AutostartState::UnitNotEnabled => {
            field("Autostart", "the unit is there but not enabled");
            info("Enable it: `xenon model npu autostart on`");
        }
    }
    Ok(())
}

/// Enable autostart and report what changed.
pub(super) async fn autostart_enable_cmd() -> AppResult<()> {
    match autostart_enable().await? {
        AutostartEnableOutcome::FullModelRunning => {
            info("The server starts at login now. Undo: `xenon model npu autostart off`");
            info("A full model runs now, so nothing changes until the next boot.");
        }
        AutostartEnableOutcome::Started => {
            ok("The server is up now and at every login. Undo: `xenon model npu autostart off`");
        }
    }
    Ok(())
}

/// Disable autostart and report it.
pub(super) async fn autostart_disable_cmd() -> AppResult<()> {
    autostart_disable().await?;
    ok("Autostart is off.");
    Ok(())
}

/// Print one line per checked model: its state, its files, its size.
///
/// # Arguments
///
/// * `results` — the check results, in the order they were asked for.
/// * `colors` — the palette the state is colored with.
/// * `indent` — the spaces before the model name.
pub fn print_model_check_results(
    results: &[ModelCheckResult],
    colors: &ColorScheme,
    indent: usize
) {
    for result in results {
        let state = if result.missing == 0 && result.wrong == 0 {
            colors.colorize("green", &result.state)
        } else {
            colors.colorize("yellow", &result.state)
        };
        println!(
            "{pad:<width$}  {id:<26}  {state}  {good}/{total} files · {gib:.1} GiB",
            pad = "",
            id = result.id,
            good = result.good,
            total = result.total,
            gib = result.size_gib,
            width = indent
        );
    }
}

/// Show NPU status.
async fn npu_status(config: &Config) -> AppResult<()> {
    let colors = scheme();
    let model_ids = configured_npu_ids(config);
    let device = NpuDevice::resolve();
    println!("NPU — the models that run on the accelerator");
    println!();
    field(
        "Device",
        &match (&device, model_ids.is_empty()) {
            (Some(found), _) => colors.colorize("green", &found.path.to_string_lossy()),
            (None, true) => colors.colorize(
                "dim",
                "none on the machine, and HALOGEN_NPU_MODELS names none"
            ),
            (None, false) => colors.colorize(
                "yellow",
                "none found — `xenon model npu host-check` shows the gates that block it"
            )
        }
    );
    field(
        "Named",
        &if model_ids.is_empty() {
            colors.colorize("yellow", "HALOGEN_NPU_MODELS names none")
        } else {
            model_ids.join(", ")
        }
    );
    if !model_ids.is_empty() {
        println!();
        println!("  On disk");
        let results = checked_on_disk(config, &model_ids).await?;
        print_model_check_results(&results, colors, 2);
    }
    let serving = {
        let _spin = Spinner::start("Reading the resident models...");
        npu_serving(config, model_ids.is_empty()).await?
    };
    println!();
    field("Resident now", &serving);
    println!();
    println!(
        "Run `xenon model npu host-check` for the gates, `xenon model npu probe` for live timings."
    );
    Ok(())
}

/// Report which NPU models the running server holds.
///
/// # Arguments
///
/// * `config` — the loaded configuration the port and the key come from.
/// * `none_named` — whether `HALOGEN_NPU_MODELS` names no model.
///
/// # Errors
///
/// Returns an error when the server probe fails.
async fn npu_serving(config: &Config, none_named: bool) -> AppResult<String> {
    let colors = scheme();
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    if server_answers(port, &api_key).await? {
        match resident_sidecars(config).await? {
            loaded if loaded.is_empty() && none_named => {
                Ok(colors.colorize("yellow", "the server answers with no NPU model"))
            }
            loaded if loaded.is_empty() => {
                Ok(colors.colorize("yellow", "none resident yet — they load on first use"))
            }
            loaded => Ok(loaded.join(", "))
        }
    } else {
        Ok(colors.colorize("yellow", "the server is not running"))
    }
}

/// List all NPU models from manifest.
async fn list_npu_models(config: &Config) -> AppResult<()> {
    let manifest = load_manifest(config).await?;
    let rows = manifest.list();
    let name_width = rows
        .iter()
        .map(|(id, _, _, _)| id.len())
        .max()
        .unwrap_or(0)
        .max(4);
    println!("NPU models — what the server can serve");
    println!();
    println!(
        "  {model:<name_width$}  {task:<12}{size:>9}",
        model = "MODEL",
        task = "TASK",
        size = "SIZE"
    );
    for (id, task, size_gib, devices) in &rows {
        println!("  {id:<name_width$}  {task:<12}{size_gib:>7.1} GiB{devices}");
    }
    Ok(())
}

/// Check NPU models against the manifest and print the result.
async fn check_cmd(config: &Config, ids: &[String]) -> AppResult<()> {
    let report = check_npu_models(config, ids).await?;
    println!("Files under {}", report.dir.display());
    print_model_check_results(&report.results, scheme(), 0);
    if !report.incomplete.is_empty() {
        println!();
        println!(
            "Not on disk for this Halogen Flash version: {}. Run: `xenon model npu fetch`",
            report.incomplete.join(", ")
        );
        return Err(AppError::Generic {
            message: "NPU models incomplete".to_string()
        });
    }
    println!();
    println!(
        "Every named model is here at the size and checksum this Halogen Flash version expects."
    );
    Ok(())
}

/// Fetch the missing NPU model files and print the result.
async fn fetch_cmd(config: &Config, ids: &[String]) -> AppResult<()> {
    let report = fetch_npu_models(config, ids).await?;
    if report.total > 0 {
        println!(
            "\nFetching {} file(s) into {} ...",
            report.total,
            report.dir.display()
        );
    }
    for (index, (model, path)) in report.downloaded.iter().enumerate() {
        println!("  {}/{} {model}/{path}", index + 1, report.total);
        println!("  downloaded and checked: {model}/{path}");
    }
    if !report.failed_first.is_empty() {
        println!();
        warn(&format!(
            "{} of {} files came back wrong — trying again",
            report.failed_first.len(),
            report.total
        ));
        for line in &report.failed_first {
            println!("{line}");
        }
    }
    if report.total > 0 {
        println!();
    }
    check_cmd(config, ids).await
}

/// Probe the resident NPU models and print the measured rows.
async fn probe_cmd(config: &Config) -> AppResult<()> {
    match probe_npu_models(config).await? {
        ProbeOutcome::NoResident => {
            println!("The server holds no NPU model, so the accelerator is not loaded.");
            println!("`xenon model npu host-check` says what holds it back.");
        }
        ProbeOutcome::Rows(rows) => {
            println!("NPU — what the accelerator answers");
            println!();
            println!(
                "  {model:<26} {route:<26} {time:>9}  answer",
                model = "MODEL",
                route = "ROUTE",
                time = "TIME"
            );
            for row in rows {
                if row.route.is_empty() {
                    println!(
                        "  {model:<26} {route:<26} {time:>9}  {note}",
                        model = row.model,
                        route = "-",
                        time = "-",
                        note = row.note
                    );
                } else {
                    println!(
                        "  {model:<26} {route:<26} {elapsed:>7}ms  {note}",
                        model = row.model,
                        route = row.route,
                        elapsed = row.elapsed_ms,
                        note = row.note
                    );
                }
            }
        }
    }
    Ok(())
}

/// Check the host gates and print the report.
async fn host_check_cmd(config: &Config) -> AppResult<()> {
    let report = host_check(config).await?;
    let colors = scheme();
    println!("NPU — the gates of the machine");
    println!();
    let iommu = match report.iommu {
        IommuState::Off => colors.colorize(
            "red",
            &format!("{PARAM_IOMMU_OFF} is on the kernel command line — the driver cannot bind the NPU, remove it")
        ),
        IommuState::Passthrough => colors.colorize(
            "green",
            "passthrough — the NPU runs and the GPU pays no address translation"
        ),
        IommuState::Translated => colors.colorize(
            "green",
            "on (translated) — the NPU runs, the GPU pays for it"
        ),
        IommuState::Absent => colors.colorize("red", "off and no groups — the NPU cannot run")
    };
    field("IOMMU", &iommu);
    field(
        "Device",
        &report.device.as_ref().map_or_else(
            || colors.colorize("red", "/dev/accel/accel0 is missing"),
            |path| colors.colorize("green", &path.to_string_lossy())
        )
    );
    let firmware = match report.firmware {
        FirmwareState::Missing => colors.colorize("red", "missing — install linux-firmware"),
        FirmwareState::Empty => colors.colorize(
            "red",
            "empty — /lib/firmware/amdnpu holds no firmware, install linux-firmware"
        ),
        FirmwareState::Present(count) => colors.colorize(
            "green",
            &format!("present — {count} files under /lib/firmware/amdnpu")
        )
    };
    field("Firmware", &firmware);
    let clock = match report.clock {
        None => colors.colorize("red", "no control under /sys/class/drm"),
        Some(top) if top.held => colors.colorize("green", &format!("held at {} MHz", top.mhz)),
        Some(top) => {
            let perf = report
                .performance
                .as_deref()
                .filter(|perf| !perf.is_empty())
                .unwrap_or("unknown")
                .to_string();
            colors.colorize(
                "yellow",
                &format!(
                    "{perf}, top level {} MHz not marked — the GPU and the NPU together need it held, or the server refuses to load the NPU model",
                    top.mhz
                )
            )
        }
    };
    field("Fabric clock", &clock);
    println!();
    if report.model_ids.is_empty() {
        println!("HALOGEN_NPU_MODELS names no NPU model yet.");
    } else {
        println!(
            "HALOGEN_NPU_MODELS names: {} ({} GiB of host memory, on top of the big model)",
            report.model_ids.join(", "),
            report.total_pinned_gib
        );
    }
    if !report.gates_clear() {
        println!();
        println!("To clear the gates: sudo xenon model npu host-install");
        println!("Without sudo: pkexec xenon model npu host-install");
    }
    Ok(())
}

/// Install the host gates and print the report.
async fn host_install_cmd() -> AppResult<()> {
    let report = host_install().await?;
    println!("NPU — the gates of the machine");
    println!();
    info("  The kernel command line");
    if !report.iommu_changed {
        println!(
            "  No systemd-boot, grubby or grub config was found — set {PARAM_IOMMU} by hand before rebooting"
        );
    }
    for note in &report.notes {
        match note {
            InstallNote::Done(text) => println!("{text}"),
            InstallNote::Warning(text) => eprintln!("{text}")
        }
    }
    info("  The fabric clock unit");
    for line in &report.clock_status {
        println!("{line}");
    }
    println!();
    println!("The gates are set. Restart the machine, then run `xenon model npu host-check`.");
    field(
        "Next",
        "`xenon model npu probe` measures what the NPU answers"
    );
    Ok(())
}
