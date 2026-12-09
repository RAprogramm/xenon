// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Professional models table using comfy-table — dynamic from manifests.

use std::collections::HashMap;

use comfy_table::{Attribute, Cell, Color, ContentArrangement, Table, presets};

use crate::{
    cli::output::{ColorScheme, scheme},
    config::Config,
    error::{AppError, AppResult},
    registry::{
        model_dir, model_installed, model_size_human,
        models::{ModelKey, ModelLabel, ModelRegistry},
        npu::{NpuManifest, npu_dir}
    },
    server::{last_used_model, running_model_key}
};

/// Model display info — populated from manifests
#[derive(Debug, Clone)]
pub struct ModelDisplay {
    pub key:         ModelKey,
    /// The name the MODEL column prints: the key for the registry models,
    /// the manifest id for the NPU sidecars.
    pub name:        String,
    pub label:       ModelLabel,
    pub group:       ModelGroup,
    pub installed:   bool,
    pub running:     bool,
    pub last_used:   bool,
    pub size:        String,
    pub local_path:  Option<String>,
    pub remote_url:  String,
    pub image:       Option<String>,
    pub context:     Option<u64>,
    pub description: String,
    pub npu_info:    Option<NpuModelInfo>
}

/// NPU model info from manifest
#[derive(Debug, Clone)]
pub struct NpuModelInfo {
    pub task:     String,
    pub devices:  String,
    pub repo:     String,
    pub revision: String
}

/// Model group for grouping
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelGroup {
    GpuMain,
    GpuPreview,
    NpuSidecar
}

/// Print professional models table.
///
/// # Errors
///
/// Returns an error when the running model cannot be determined, the NPU
/// manifest cannot be read, or the remote catalog cannot be fetched.
pub async fn print_models_table(
    config: &Config,
    filter: crate::cli::args::ModelFilter,
    group_by: crate::cli::args::GroupBy,
    sort_by: crate::cli::args::SortBy,
    reverse: bool,
    names_only: bool,
    _colors: &ColorScheme
) -> AppResult<()> {
    let displays = collect_model_displays(config)?;

    if filter == crate::cli::args::ModelFilter::Remote {
        return print_remote_catalog().await;
    }

    let filtered: Vec<_> = displays
        .into_iter()
        .filter(|m| matches_filter(m, &filter))
        .collect();

    if filtered.is_empty() {
        eprintln!("No model matches the filter.");
        return Ok(());
    }

    let mut sorted = filtered;
    sort_models(&mut sorted, sort_by, reverse);

    if names_only {
        for m in sorted {
            println!("{}", m.key);
        }
        return Ok(());
    }

    let sorted_refs: Vec<&ModelDisplay> = sorted.iter().collect();
    match group_by {
        crate::cli::args::GroupBy::Type => print_grouped_by_type(&sorted),
        crate::cli::args::GroupBy::Size => {
            print_single_table(&sorted_refs, "All Models (by Size)");
        }
        crate::cli::args::GroupBy::Name => {
            print_single_table(&sorted_refs, "All Models (by Name)");
        }
        crate::cli::args::GroupBy::Status => print_grouped_by_status(&sorted)
    }

    Ok(())
}

const fn matches_filter(model: &ModelDisplay, filter: &crate::cli::args::ModelFilter) -> bool {
    match filter {
        crate::cli::args::ModelFilter::All | crate::cli::args::ModelFilter::Remote => true,
        crate::cli::args::ModelFilter::Installed => model.installed,
        crate::cli::args::ModelFilter::Available => !model.installed,
        crate::cli::args::ModelFilter::Running => model.running,
        crate::cli::args::ModelFilter::Gpu => {
            matches!(model.group, ModelGroup::GpuMain | ModelGroup::GpuPreview)
        }
        crate::cli::args::ModelFilter::Npu => matches!(model.group, ModelGroup::NpuSidecar)
    }
}

/// Print the model catalog the upstream account publishes on Hugging Face.
async fn print_remote_catalog() -> AppResult<()> {
    let catalog = crate::registry::upstream::fetch_catalog()
        .await
        .map_err(|error| AppError::Generic {
            message: format!(
                "Couldn't reach Hugging Face. Check your internet connection and run `hfs model \
                 list remote` again: {error}"
            )
        })?;

    println!("Models — the catalog of peonist-ai on Hugging Face");
    println!();
    for model in catalog {
        println!("  {model}");
    }
    Ok(())
}

/// The number and the unit of a size the table shows.
fn size_number_and_unit(text: &str) -> (&str, u64) {
    for (suffix, unit) in [
        ("GiB", 1024_u64.pow(3)),
        ("MiB", 1024_u64.pow(2)),
        ("KiB", 1024)
    ] {
        if let Some(number) = text.strip_suffix(suffix) {
            return (number, unit);
        }
    }

    (text, 1)
}

/// The size in bytes of a size the table shows.
fn size_in_bytes(text: &str) -> u64 {
    let text = text.trim().trim_start_matches('~');
    if text == "-" || text.is_empty() {
        return 0;
    }

    let (number, unit) = size_number_and_unit(text);

    let number = number.trim();
    let (whole, fraction) = match number.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (number, "")
    };

    let whole = whole.parse::<u64>().unwrap_or(0);
    let fraction_value = fraction.parse::<u64>().unwrap_or(0);
    let digits = u32::try_from(fraction.len()).unwrap_or(0);
    let scale = 10_u64.pow(digits);

    whole
        .saturating_mul(unit)
        .saturating_add(fraction_value.saturating_mul(unit) / scale)
}

/// The rank of a model in the status order.
const fn status_rank(model: &ModelDisplay) -> u8 {
    if model.running {
        0
    } else if model.installed {
        1
    } else {
        2
    }
}

fn sort_models(models: &mut [ModelDisplay], sort_by: crate::cli::args::SortBy, reverse: bool) {
    models.sort_by(|a, b| {
        let ord = match sort_by {
            crate::cli::args::SortBy::Name => a.label.to_string().cmp(&b.label.to_string()),
            crate::cli::args::SortBy::Size => size_in_bytes(&a.size).cmp(&size_in_bytes(&b.size)),
            crate::cli::args::SortBy::Status => status_rank(a).cmp(&status_rank(b)),
            crate::cli::args::SortBy::LastUsed => {
                i32::from(b.last_used).cmp(&i32::from(a.last_used))
            }
        };
        if reverse { ord.reverse() } else { ord }
    });
}

fn print_grouped_by_type(models: &[ModelDisplay]) {
    let mut groups: HashMap<ModelGroup, Vec<&ModelDisplay>> = HashMap::new();
    for m in models {
        groups.entry(m.group).or_default().push(m);
    }

    let group_order = [
        (ModelGroup::GpuMain, "Models on the graphics processor"),
        (ModelGroup::GpuPreview, "Preview models"),
        (ModelGroup::NpuSidecar, "Models on the accelerator")
    ];

    for (group, title) in group_order {
        if let Some(list) = groups.get(&group)
            && !list.is_empty()
        {
            print_single_table(list, title);
        }
    }
}

fn print_grouped_by_status(models: &[ModelDisplay]) {
    let mut running = Vec::new();
    let mut installed = Vec::new();
    let mut available = Vec::new();

    for m in models {
        if m.running {
            running.push(m);
        } else if m.installed {
            installed.push(m);
        } else {
            available.push(m);
        }
    }

    if !running.is_empty() {
        print_single_table(&running, "Running");
    }
    if !installed.is_empty() {
        print_single_table(&installed, "Installed");
    }
    if !available.is_empty() {
        print_single_table(&available, "Available");
    }
}

fn print_single_table(models: &[&ModelDisplay], title: &str) {
    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![
            Cell::new("MODEL").add_attribute(Attribute::Bold),
            Cell::new("STATUS").add_attribute(Attribute::Bold),
            Cell::new("SIZE").add_attribute(Attribute::Bold),
            Cell::new("LOCATION").add_attribute(Attribute::Bold),
            Cell::new("DETAILS").add_attribute(Attribute::Bold),
        ]);

    for m in models {
        let status = format_status_cell(m);
        let size = format_size_cell(m);
        let location = format_location_cell(m);
        let details = format_details_cell(m);

        table.add_row(vec![
            Cell::new(m.name.clone()),
            status,
            size,
            location,
            details,
        ]);
    }

    if !title.is_empty() && title != "All Models (by Size)" && title != "All Models (by Name)" {
        let colors = scheme();
        println!();
        println!("{}", colors.colorize("bold", title));
    }
    println!("{table}");
}

fn format_status_cell(model: &ModelDisplay) -> Cell {
    if model.running {
        Cell::new("● RUNNING")
            .fg(Color::Green)
            .add_attribute(Attribute::Bold)
    } else if model.installed {
        if model.last_used {
            Cell::new("★ INSTALLED")
                .fg(Color::Yellow)
                .add_attribute(Attribute::Bold)
        } else {
            Cell::new("○ INSTALLED").fg(Color::Cyan)
        }
    } else {
        Cell::new("◯ AVAILABLE").fg(Color::DarkGrey)
    }
}

fn format_size_cell(model: &ModelDisplay) -> Cell {
    if model.installed {
        Cell::new(model.size.clone()).fg(Color::Green)
    } else if model.size == "—" {
        Cell::new(model.size.clone()).fg(Color::DarkGrey)
    } else {
        let size = format!("~{}", model.size.trim_start_matches('~'));
        Cell::new(size).fg(Color::DarkGrey)
    }
}

fn format_location_cell(model: &ModelDisplay) -> Cell {
    if model.installed {
        model.local_path.as_ref().map_or_else(
            || Cell::new("—").fg(Color::DarkGrey),
            |path| {
                let home = dirs::home_dir().unwrap_or_default();
                let home_str = home.to_string_lossy();
                let short = path.replace(&*home_str, "~");
                Cell::new(short).fg(Color::Cyan)
            }
        )
    } else {
        Cell::new(short_repo(&model.remote_url)).fg(Color::Blue)
    }
}

/// The repository of a model without the address of the site.
///
/// # Arguments
///
/// * `url` — the address of the repository.
///
/// # Returns
///
/// The owner and the name of the repository.
fn short_repo(url: &str) -> String {
    url.strip_prefix("https://huggingface.co/")
        .unwrap_or(url)
        .to_string()
}

fn format_details_cell(model: &ModelDisplay) -> Cell {
    let mut parts = Vec::new();

    if let Some(ctx) = model.context {
        parts.push(format!("ctx={}", format_context(ctx)));
    }
    if let Some(img) = &model.image {
        parts.push(format!("version={}", image_tag(img)));
    }
    if let Some(npu) = &model.npu_info {
        parts.push(format!("task={}", npu.task));
        if !npu.devices.is_empty() {
            parts.push(format!("dev={}", npu.devices));
        }
    }
    if !model.description.is_empty() {
        parts.push(model.description.clone());
    }

    if parts.is_empty() {
        Cell::new("—").fg(Color::DarkGrey)
    } else {
        Cell::new(parts.join(" · "))
    }
}

fn format_context(ctx: u64) -> String {
    if ctx >= 1_000_000 {
        format!("{}M", ctx / 1_000_000)
    } else if ctx >= 1_000 {
        format!("{}K", ctx / 1_000)
    } else {
        ctx.to_string()
    }
}

/// The version of an image, without the name that follows it.
///
/// # Arguments
///
/// * `image` — the image reference.
///
/// # Returns
///
/// The version of the image.
fn image_tag(image: &str) -> String {
    let tag = image.split(':').next_back().unwrap_or(image);
    tag.split('-').next().unwrap_or(tag).to_string()
}

/// The models that run on the GPU and hold the weights.
fn main_model_displays(
    config: &Config,
    running: Option<ModelKey>,
    last_used: ModelKey
) -> Vec<ModelDisplay> {
    let main_models = [
        (ModelKey::Qwen, "qwen38-flash-next-v2.hgn"),
        (ModelKey::Qwen27B, "qwen38-27b-ht4.hgn"),
        (ModelKey::Qwen4_35B, "qwen4-35b-a3b-ht4.hgn")
    ];

    main_models
        .into_iter()
        .map(|(key, default_checkpoint)| {
            let registry = ModelRegistry::from_key(key);
            let dir = model_dir(key, config);
            let installed = model_installed(key, config);
            let size = if installed {
                model_size_human(&key, config)
            } else {
                estimate_download_size_from_checkpoint(default_checkpoint)
            };

            let description = get_quant_info_for_checkpoint(default_checkpoint);

            ModelDisplay {
                key,
                name: key.to_string(),
                label: registry.label,
                group: ModelGroup::GpuMain,
                installed,
                running: running == Some(key),
                last_used: last_used == key,
                size,
                local_path: installed.then(|| dir.to_string_lossy().to_string()),
                remote_url: format!("https://huggingface.co/peonist-ai/halogen-{}", key.as_str()),
                image: registry.image,
                context: registry.context,
                description,
                npu_info: None
            }
        })
        .collect()
}

/// The models that run on the GPU and serve a task of their own.
fn preview_model_displays(
    config: &Config,
    running: Option<ModelKey>,
    last_used: ModelKey
) -> Vec<ModelDisplay> {
    [ModelKey::Inkling, ModelKey::Flint]
        .into_iter()
        .map(|key| {
            let registry = ModelRegistry::from_key(key);
            let dir = model_dir(key, config);
            let installed = model_installed(key, config);
            let size = if installed {
                model_size_human(&key, config)
            } else {
                estimate_download_size(key)
            };

            let description = String::new();

            ModelDisplay {
                key,
                name: key.to_string(),
                label: registry.label,
                group: ModelGroup::GpuPreview,
                installed,
                running: running == Some(key),
                last_used: last_used == key,
                size,
                local_path: installed.then(|| dir.to_string_lossy().to_string()),
                remote_url: format!("https://huggingface.co/peonist-ai/halogen-{}", key.as_str()),
                image: registry.image,
                context: registry.context,
                description,
                npu_info: None
            }
        })
        .collect()
}

/// The models the NPU sidecar holds, as the image manifest names them.
fn npu_model_displays(config: &Config) -> Vec<ModelDisplay> {
    let Ok(manifest) = load_npu_manifest(config) else {
        return Vec::new();
    };

    manifest
        .models
        .iter()
        .map(|(id, npu_model)| {
            let npu_model_dir = npu_dir().join(id);
            let installed = npu_model_dir.exists()
                && npu_model_dir
                    .read_dir()
                    .is_ok_and(|mut entries| entries.next().is_some());
            let size = if installed {
                let measured = crate::registry::dir_size_human(&npu_model_dir);
                if measured == "-" || measured.starts_with("0 ") {
                    let gib = npu_model.total_size_gib();
                    if gib > 0.0 {
                        format!("~{gib:.1} GiB")
                    } else {
                        measured
                    }
                } else {
                    measured
                }
            } else {
                let gib = npu_model.total_size_gib();
                if gib > 0.0 {
                    format!("{gib:.1} GiB")
                } else {
                    "—".to_string()
                }
            };

            ModelDisplay {
                key: ModelKey::Qwen,
                name: id.clone(),
                label: ModelLabel::Inkling,
                group: ModelGroup::NpuSidecar,
                installed,
                running: false,
                last_used: false,
                size,
                local_path: installed.then(|| npu_model_dir.to_string_lossy().to_string()),
                remote_url: format!("https://huggingface.co/{}", npu_model.repo),
                image: None,
                context: None,
                description: String::new(),
                npu_info: Some(NpuModelInfo {
                    task:     npu_model.task.clone(),
                    devices:  npu_model.devices.clone(),
                    repo:     npu_model.repo.clone(),
                    revision: npu_model.revision.clone()
                })
            }
        })
        .collect()
}

/// Collect all model display info dynamically from manifests
fn collect_model_displays(config: &Config) -> AppResult<Vec<ModelDisplay>> {
    let running = running_model_key()?;
    let last_used = last_used_model().unwrap_or(ModelKey::Qwen);

    let mut displays = main_model_displays(config, running, last_used);
    displays.extend(preview_model_displays(config, running, last_used));
    displays.extend(npu_model_displays(config));

    Ok(displays)
}

fn get_quant_info_for_checkpoint(checkpoint: &str) -> String {
    if checkpoint.contains("v2") {
        "v2".to_string()
    } else if checkpoint.contains("ht43") {
        "ht43".to_string()
    } else if checkpoint.contains("w4b") {
        "w4b".to_string()
    } else if checkpoint.contains("ht4") {
        "ht4".to_string()
    } else {
        "quant".to_string()
    }
}

fn estimate_download_size_from_checkpoint(checkpoint: &str) -> String {
    if checkpoint.contains("v2") {
        "110 GiB".to_string()
    } else if checkpoint.contains("ht43") {
        "102 GiB".to_string()
    } else if checkpoint.contains("w4b") {
        "118 GiB".to_string()
    } else if checkpoint.contains("27b") {
        "13 GiB".to_string()
    } else if checkpoint.contains("35b") {
        "18 GiB".to_string()
    } else {
        "? GiB".to_string()
    }
}

fn estimate_download_size(key: ModelKey) -> String {
    match key {
        ModelKey::Qwen => "110 GiB".to_string(),
        ModelKey::Qwen27B => "13 GiB".to_string(),
        ModelKey::Qwen4_35B => "18 GiB".to_string(),
        ModelKey::Inkling => "19 GiB".to_string(),
        ModelKey::Flint => "25 GiB".to_string()
    }
}

fn load_npu_manifest(config: &Config) -> AppResult<NpuManifest> {
    let image = config
        .halogen_image
        .as_ref()
        .ok_or_else(|| AppError::ConfigInvalid {
            path:   config
                .source_path
                .as_ref()
                .map_or_default(|p| p.display().to_string()),
            reason: "HALOGEN_IMAGE not set".to_string()
        })?;

    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".cache"))
        .join("halogen-flash");
    let cache_file = cache_dir.join("npu-manifest.txt");
    let cache_image_file = cache_dir.join("npu-manifest.image");

    let image_digest = std::process::Command::new("podman")
        .args(["image", "inspect", image, "--format", "{{.Id}}"])
        .output()?
        .stdout;
    let image_digest = String::from_utf8_lossy(&image_digest).trim().to_string();

    let cached_digest = std::fs::read_to_string(&cache_image_file).unwrap_or_default();
    if cached_digest == image_digest && cache_file.exists() {
        let content = std::fs::read_to_string(&cache_file)?;
        return NpuManifest::parse(&content);
    }

    let output = std::process::Command::new("podman")
        .args([
            "run",
            "--rm",
            "--pull=never",
            "--network",
            "none",
            "--entrypoint",
            "/bin/cat",
            image,
            "/opt/halogen/npu/models.txt"
        ])
        .output()?;

    if !output.status.success() {
        return Err(AppError::Generic {
            message: "Failed to read NPU manifest".to_string()
        });
    }

    let content = String::from_utf8_lossy(&output.stdout);
    let content_str = content.to_string();
    let manifest = NpuManifest::parse(&content_str)?;

    std::fs::create_dir_all(&cache_dir).ok();
    std::fs::write(&cache_file, &content_str).ok();
    std::fs::write(&cache_image_file, &image_digest).ok();

    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_context() {
        assert_eq!(format_context(262_144), "262K");
        assert_eq!(format_context(1_048_576), "1M");
    }

    #[test]
    fn test_get_quant_info() {
        assert_eq!(
            get_quant_info_for_checkpoint("qwen38-flash-next-v2.hgn"),
            "v2"
        );
        assert_eq!(
            get_quant_info_for_checkpoint("qwen38-flash-next-ht43.hgn"),
            "ht43"
        );
        assert_eq!(get_quant_info_for_checkpoint("qwen38-27b-ht4.hgn"), "ht4");
    }
}
