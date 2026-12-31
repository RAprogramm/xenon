// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

use comfy_table::{Attribute, Cell, Color};

use super::display::ModelDisplay;
use crate::{config::images::tag_of, registry::ModelState};

#[must_use]
pub fn format_status_cell(model: &ModelDisplay) -> Cell {
    if model.running {
        Cell::new("● RUNNING")
            .fg(Color::Green)
            .add_attribute(Attribute::Bold)
    } else if model.state == ModelState::Complete {
        if model.last_used {
            Cell::new("★ INSTALLED")
                .fg(Color::Yellow)
                .add_attribute(Attribute::Bold)
        } else {
            Cell::new("○ INSTALLED").fg(Color::Cyan)
        }
    } else if model.state == ModelState::Partial {
        Cell::new("◐ PARTIAL").fg(Color::Yellow)
    } else {
        Cell::new("◯ AVAILABLE").fg(Color::DarkGrey)
    }
}

/// The name text the model column carries, without its colour.
///
/// The row reads the model two ways: the label the catalog gives it, and the
/// key the model commands take — the registry key for the stock models, the
/// catalog key for the added ones. The text carries both, so the name on the
/// screen is the name the terminal accepts. A row whose label already is that
/// key, the NPU sidecars, carries the name once and never twice.
///
/// # Arguments
///
/// * `model` — the row the name prints for.
#[must_use]
pub fn name_text(model: &ModelDisplay) -> String {
    if model.name == model.label {
        model.label.clone()
    } else {
        format!("{} ({})", model.label, model.name)
    }
}

#[must_use]
pub fn format_name_cell(model: &ModelDisplay) -> Cell {
    Cell::new(name_text(model)).fg(Color::White)
}

/// The size text the size column carries, without its colour.
///
/// # Arguments
///
/// * `model` — the row the size prints for.
#[must_use]
pub fn size_text(model: &ModelDisplay) -> String {
    if model.state.on_disk() || model.size == "—" {
        model.size.clone()
    } else {
        format!("~{}", model.size.trim_start_matches('~'))
    }
}

#[must_use]
pub fn format_size_cell(model: &ModelDisplay) -> Cell {
    let text = size_text(model);
    let color = if model.state.on_disk() {
        Color::Green
    } else {
        Color::DarkGrey
    };
    Cell::new(text).fg(color)
}

#[must_use]
pub fn format_location_cell(model: &ModelDisplay) -> Cell {
    if model.state.on_disk() {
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

/// The details text the details column carries, without its colour.
///
/// # Arguments
///
/// * `model` — the row the details print for.
#[must_use]
pub fn details_text(model: &ModelDisplay) -> String {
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
        "—".to_string()
    } else {
        parts.join(" · ")
    }
}

#[must_use]
pub fn format_details_cell(model: &ModelDisplay) -> Cell {
    Cell::new(details_text(model)).fg(Color::DarkGrey)
}

/// The context length as the tables and the detail view print it.
///
/// # Arguments
///
/// * `ctx` — the context length in tokens.
#[must_use]
pub fn format_context(ctx: u64) -> String {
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
    let tag = tag_of(image);
    tag.split('-').next().unwrap_or(tag).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        models::table::display::ModelGroup,
        registry::{
            ModelState,
            models::{MODEL_KEYS, ModelKey}
        }
    };

    /// A row that carries only what the name column reads.
    fn row(name: &str, label: &str) -> ModelDisplay {
        ModelDisplay {
            name:        name.to_string(),
            label:       label.to_string(),
            group:       ModelGroup::GpuMain,
            state:       ModelState::Missing,
            running:     false,
            last_used:   false,
            size:        String::new(),
            local_path:  None,
            remote_url:  String::new(),
            image:       None,
            context:     None,
            description: String::new(),
            npu_info:    None
        }
    }

    #[test]
    fn test_format_context() {
        assert_eq!(format_context(262_144), "262K");
        assert_eq!(format_context(1_048_576), "1M");
    }

    #[test]
    fn the_name_cell_reads_the_label_with_the_key_beside_it() {
        assert_eq!(
            name_text(&row("qwen3.8", "Qwen3.8-Flash-Next")),
            "Qwen3.8-Flash-Next (qwen3.8)"
        );
        assert_eq!(
            name_text(&row("gpt-oss-20b", "GPT-OSS-20B")),
            "GPT-OSS-20B (gpt-oss-20b)"
        );
    }

    #[test]
    fn the_name_cell_never_repeats_a_label_that_is_its_own_key() {
        assert_eq!(
            name_text(&row("whisper-0.6b", "whisper-0.6b")),
            "whisper-0.6b"
        );
    }

    #[test]
    fn the_key_the_name_cell_shows_is_one_the_parser_takes() {
        for key in MODEL_KEYS {
            let shown = name_text(&row(&key.to_string(), &key.display_label()));
            let key_shown = shown
                .strip_suffix(')')
                .and_then(|rest| rest.rsplit_once(" ("))
                .map_or("", |(_, key)| key);
            assert_eq!(key_shown, key.as_str(), "{shown}");
            assert!(
                key_shown.parse::<ModelKey>().is_ok(),
                "{key_shown} is no key the parser takes"
            );
        }
    }
}
