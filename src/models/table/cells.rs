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

    #[test]
    fn test_format_context() {
        assert_eq!(format_context(262_144), "262K");
        assert_eq!(format_context(1_048_576), "1M");
    }
}
