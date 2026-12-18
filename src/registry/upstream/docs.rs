// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The facts read out of the upstream documentation pages.

use super::model::{IMAGE_REPO_PATH, IMAGE_REPOSITORY};

/// Root of the upstream documentation.
pub const DOCS_ROOT: &str =
    "https://raw.githubusercontent.com/peonist-ai/halogen-flash-server/main/docs";

/// Model keys and the upstream page that describes each of them.
pub const MODEL_PAGES: &[(&str, &str, &str)] = &[
    ("qwen", "Qwen3.8-Flash-Next", "getting-started"),
    ("qwen27b", "Qwen3.8-27B", "qwen3.8-27b"),
    ("qwen4-35b", "Qwen4-35B-A3B", "qwen4-35b-a3b"),
    ("inkling", "Inkling-2-Mini", "inkling-preview"),
    ("flint", "Flint", "flint-preview"),
];

/// Find the weights repository the upstream names.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The repository, or `None` when the text names none.
pub fn find_hf_repo(text: &str) -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();

    let mut rest = text;
    while let Some(position) = rest.find("huggingface.co/") {
        let after = &rest[position + "huggingface.co/".len()..];
        let end = ident_prefix_len(after, true);
        candidates.push(after[..end].trim_end_matches('/').to_string());
        rest = &after[end..];
    }

    for marker in [
        "hf download ",
        "huggingface-cli download ",
        "HALOGEN_DOWNLOAD=",
    ] {
        let mut search = text;
        while let Some(position) = search.find(marker) {
            let after = &search[position + marker.len()..];
            let end = ident_prefix_len(after, true);
            candidates.push(after[..end].to_string());
            search = &after[end..];
        }
    }

    candidates
        .into_iter()
        .filter(|candidate| candidate.contains('/'))
        .filter(|candidate| !candidate.ends_with(IMAGE_REPO_PATH))
        .find(|candidate| candidate.contains("halogen") || candidate.contains("flint"))
}

/// Find the checkpoint file the upstream names.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The file name, or `None` when the text names none.
pub fn find_checkpoint(text: &str) -> Option<String> {
    for line in text.lines() {
        if line.starts_with('|')
            && line.contains("the checkpoint")
            && let Some(name) = backticked_name(line)
        {
            return Some(name);
        }
    }

    if let Some(name) = after_marker(text, "HALOGEN_CHECKPOINT=/models/") {
        return Some(name);
    }

    let folder_marker = "into `~/halogen-models/";
    if let Some(position) = text.find(folder_marker) {
        let after = &text[position + folder_marker.len()..];
        let end = after.find('`').unwrap_or(after.len());
        let name = after[..end].to_string();
        if !name.is_empty() {
            return Some(name);
        }
    }

    None
}

/// Read the first name in backticks.
///
/// # Arguments
///
/// * `text` — text to read.
///
/// # Returns
///
/// The name, or `None` when the text carries none.
fn backticked_name(text: &str) -> Option<String> {
    let start = text.find('`')? + 1;
    let rest = &text[start..];
    let end = rest.find('`')?;
    Some(rest[..end].to_string())
}

/// Length of the identifier prefix of the text.
///
/// Identifier characters are ASCII alphanumeric, `-`, `_`, `.`. If
/// `allow_slash` is true, `/` is also allowed (for repo paths).
fn ident_prefix_len(s: &str, allow_slash: bool) -> usize {
    s.find(|character: char| {
        !character.is_ascii_alphanumeric()
            && character != '-'
            && character != '_'
            && character != '.'
            && !(allow_slash && character == '/')
    })
    .unwrap_or(s.len())
}

/// Read the token that follows a marker.
///
/// # Arguments
///
/// * `text` — text to read.
/// * `marker` — marker to look for.
///
/// # Returns
///
/// The token, or `None` when the text carries none.
fn after_marker(text: &str, marker: &str) -> Option<String> {
    let position = text.find(marker)? + marker.len();
    let rest = &text[position..];
    let end = ident_prefix_len(rest, false);
    let value = &rest[..end];
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

/// Find the context length the upstream names.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The context length in tokens, or `None` when the text names none.
pub fn find_context(text: &str) -> Option<u64> {
    if let Some(position) = text.find("-token context") {
        let before = &text[..position];
        let digits: String = before
            .chars()
            .rev()
            .take_while(|character| character.is_ascii_digit() || *character == ',')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if let Ok(value) = digits.replace(',', "").parse::<u64>() {
            return Some(value);
        }
    }

    if let Some(position) = text.find("up to ") {
        let rest = &text[position + "up to ".len()..];
        let digits: String = rest
            .chars()
            .take_while(|character| character.is_ascii_digit() || *character == ',')
            .collect();
        if let Ok(value) = digits.replace(',', "").parse::<u64>() {
            return Some(value);
        }
    }

    None
}

/// Find the model name the engine serves when a model runs alone.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The model name, or `None` when the text names none.
pub fn find_serve_model(text: &str) -> Option<String> {
    after_marker(text, "HALOGEN_SERVE_MODEL=")
}

/// Find the image tag the upstream names.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The tag, or `None` when the text names none.
pub fn find_image_tag(text: &str) -> Option<String> {
    after_marker(text, &format!("{IMAGE_REPOSITORY}:"))
}

/// Find the preview suffix an image tag ends with.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The suffix, for example `-inkling-preview`, or `None` when the text names
/// none.
pub fn find_preview_suffix(text: &str) -> Option<String> {
    let tag = find_image_tag(text)?;
    let position = tag.find('-')?;
    let suffix = tag[position..].to_string();
    if suffix.contains("preview") {
        Some(suffix)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_hf_repo_from_link() {
        let text = "The weights are in [peonist-ai/halogen-qwen3.8-27b-ht4](https://huggingface.co/peonist-ai/halogen-qwen3.8-27b-ht4):";
        assert_eq!(
            find_hf_repo(text),
            Some("peonist-ai/halogen-qwen3.8-27b-ht4".to_string())
        );
    }

    #[test]
    fn test_find_hf_repo_from_download_command() {
        let text = "huggingface-cli download RecursiveSI/flint-v1.1-int4 \\\n  --revision 9f9dcd";
        assert_eq!(
            find_hf_repo(text),
            Some("RecursiveSI/flint-v1.1-int4".to_string())
        );
    }

    #[test]
    fn test_find_hf_repo_skips_the_image_repository() {
        let text = "ghcr.io/peonist-ai/halogen-flash-server:0.21.0-flint-preview";
        assert_eq!(find_hf_repo(text), None);
    }

    #[test]
    fn test_find_checkpoint_from_table() {
        let text = "| `qwen4-35b-a3b-ht4.hgn` | 18.4 GB | the checkpoint, 4 bits a weight |";
        assert_eq!(
            find_checkpoint(text),
            Some("qwen4-35b-a3b-ht4.hgn".to_string())
        );
    }

    #[test]
    fn test_find_checkpoint_from_flag() {
        let text = "-e HALOGEN_CHECKPOINT=/models/qwen38-27b-ht4.hgn \\";
        assert_eq!(
            find_checkpoint(text),
            Some("qwen38-27b-ht4.hgn".to_string())
        );
    }

    #[test]
    fn test_find_context() {
        assert_eq!(
            find_context("a 262,144-token context and four slots"),
            Some(262_144)
        );
        assert_eq!(
            find_context("up to 1,048,576 tokens, and says what it chose"),
            Some(1_048_576)
        );
        assert_eq!(find_context("no context here"), None);
    }

    #[test]
    fn test_find_serve_model() {
        assert_eq!(
            find_serve_model("-e HALOGEN_SERVE_MODEL=flint"),
            Some("flint".to_string())
        );
        assert_eq!(find_serve_model("nothing"), None);
    }

    #[test]
    fn test_find_image_tag() {
        let text = "ghcr.io/peonist-ai/halogen-flash-server:0.20.7-inkling-preview";
        assert_eq!(
            find_image_tag(text),
            Some("0.20.7-inkling-preview".to_string())
        );
    }

    #[test]
    fn test_find_preview_suffix() {
        let text = "ghcr.io/peonist-ai/halogen-flash-server:0.21.0-flint-preview";
        assert_eq!(
            find_preview_suffix(text),
            Some("-flint-preview".to_string())
        );
    }
}
