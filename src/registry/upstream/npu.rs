// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The small models the upstream serves on the NPU, read live.
//!
//! The names and the repositories come from the NPU documentation page and
//! the Hugging Face account, the sizes from the file listings. A model the
//! static catalog does not know yet shows up here with its facts, so a new
//! upstream model appears without a xenon release.

use serde::{Deserialize, Serialize};

use super::{docs::DOCS_ROOT, model::UpstreamFile};
use crate::{error::AppResult, weights::gibibytes_f64};

/// The root of the Hugging Face model API.
const HF_API: &str = "https://huggingface.co/api/models";

/// The prefix the NPU repositories carry.
pub const NPU_REPO_PREFIX: &str = "halogen-npu-";

/// One NPU model the upstream serves, read at refresh time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpstreamNpu {
    /// The name a request's `model` field carries.
    pub name:       String,
    /// The weights repository, empty for a programs-only entry.
    pub repository: String,
    /// The disk size of the model's files, in GiB; the memory the model
    /// takes grows up to this.
    pub gib:        f64,
    /// Whether the static catalog knows the model already.
    pub known:      bool
}

/// Read the NPU catalog: the documented models first, the account's
/// repositories beside them.
///
/// # Errors
///
/// Returns an error when the documentation page cannot be read; a
/// repository that stays silent is skipped, and the caller falls back to
/// the static catalog for what is missing.
pub async fn fetch(client: &reqwest::Client) -> AppResult<Vec<UpstreamNpu>> {
    let text = client
        .get(format!("{DOCS_ROOT}/NPU.md"))
        .send()
        .await?
        .text()
        .await?;
    let mut models = parse_doc(&text);
    let account: Vec<serde_json::Value> = client
        .get(format!("{HF_API}?author=peonist-ai&limit=100"))
        .send()
        .await?
        .json()
        .await?;
    let repos: Vec<String> = account
        .iter()
        .filter_map(|entry| entry.get("modelId").and_then(|value| value.as_str()))
        .filter(|repo| repo.starts_with(&format!("peonist-ai/{NPU_REPO_PREFIX}")))
        .map(|repo| repo.trim_start_matches("peonist-ai/").to_string())
        .collect();
    for repo in repos {
        let name = repo.trim_start_matches(NPU_REPO_PREFIX).to_string();
        if models.iter().any(|model: &UpstreamNpu| model.name == name) {
            continue;
        }
        let files = super::fetch_hf_files(client, &format!("peonist-ai/{repo}")).await?;
        models.push(UpstreamNpu {
            name,
            repository: repo,
            gib: files_gib(&files),
            known: false
        });
    }
    models.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(models)
}

/// Parse the documented table: `| `name` | [repo](url) |`.
fn parse_doc(text: &str) -> Vec<UpstreamNpu> {
    let mut models = Vec::new();
    for line in text.lines() {
        let Some(row) = line.strip_prefix("| `") else {
            continue;
        };
        let Some((name, rest)) = row.split_once("` |") else {
            continue;
        };
        let name = name.trim().to_string();
        if name.is_empty() || !rest.contains("/halogen-") {
            continue;
        }
        let repository = rest
            .split_once("](https://huggingface.co/")
            .and_then(|(_, tail)| tail.split(')').next())
            .and_then(|url| url.strip_prefix("peonist-ai/"))
            .unwrap_or_default()
            .to_string();
        if models.iter().any(|model: &UpstreamNpu| model.name == name) {
            continue;
        }
        models.push(UpstreamNpu {
            name,
            repository,
            gib: 0.0,
            known: true
        });
    }
    models
}

/// Every repository of the account, big and small, as `<owner>/<name>`.
///
/// The listing paginates: the answer carries the cursor of the next page in
/// its `Link` header, and every page is walked until the last one.
///
/// # Arguments
///
/// * `client` — the HTTP client the listing goes through.
/// * `owner` — the Hugging Face account to list.
///
/// # Errors
///
/// Returns an error when the account listing cannot be read.
pub async fn account_repos(client: &reqwest::Client, owner: &str) -> AppResult<Vec<String>> {
    let prefix = format!("{owner}/");
    let mut repos = Vec::new();
    let mut url = format!("{HF_API}?author={owner}&limit=100");
    for _ in 0..20 {
        let response = client.get(&url).send().await?;
        let next = response
            .headers()
            .get(reqwest::header::LINK)
            .and_then(|value| value.to_str().ok())
            .and_then(link_next_url);
        let page: Vec<serde_json::Value> = response.json().await?;
        repos.extend(
            page.iter()
                .filter_map(|entry| entry.get("modelId").and_then(|value| value.as_str()))
                .filter(|repo| repo.starts_with(&prefix))
                .map(str::to_string)
        );
        let Some(next) = next else { break };
        url = next;
    }
    Ok(repos)
}

/// The URL of the `rel="next"` page of a paginated answer, when there is one.
pub(crate) fn link_next_url(header: &str) -> Option<String> {
    header
        .split(',')
        .map(str::trim)
        .find(|part| part.contains("rel=\"next\""))
        .and_then(|part| part.split('<').nth(1))
        .and_then(|part| part.split('>').next())
        .filter(|url| url.starts_with("http"))
        .map(str::to_string)
}

/// The disk size of one repository, in GiB.
///
/// # Errors
///
/// Returns an error when the file listing cannot be read.
pub async fn repo_gib(client: &reqwest::Client, repo: &str) -> AppResult<f64> {
    let files = super::fetch_hf_files(client, repo).await?;
    Ok(files_gib(&files))
}

/// The model card of one repository: its README, empty when it has none.
///
/// # Errors
///
/// Returns an error when the card cannot be read for a reason other than
/// its absence.
pub async fn repo_card(client: &reqwest::Client, repo: &str) -> AppResult<String> {
    let response = client
        .get(format!(
            "https://huggingface.co/{repo}/resolve/main/README.md"
        ))
        .send()
        .await?;
    if !response.status().is_success() {
        return Ok(String::new());
    }
    Ok(response.text().await?)
}

/// The disk size of a file set, in GiB.
fn files_gib(files: &[UpstreamFile]) -> f64 {
    let bytes: u64 = files.iter().map(|file| file.size).sum();
    gibibytes_f64(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documented_table_parses_into_names_and_repos() {
        let text = "| `decider-0.8b` | [peonist-ai/halogen-npu-decider-0.8b](https://huggingface.co/peonist-ai/halogen-npu-decider-0.8b) |\n\
                    | `qwen3-asr-0.6b` | [peonist-ai/halogen-npu-qwen3-asr-0.6b](https://huggingface.co/peonist-ai/halogen-npu-qwen3-asr-0.6b) |\n";
        let models = parse_doc(text);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "decider-0.8b");
        assert_eq!(models[0].repository, "halogen-npu-decider-0.8b");
        assert!(models[0].known);
        assert_eq!(models[1].name, "qwen3-asr-0.6b");
    }

    #[test]
    fn a_spotter_row_without_the_npu_prefix_parses() {
        let text = "| `halogen-spotter-0.6b` | [peonist-ai/halogen-spotter-0.6b](https://huggingface.co/peonist-ai/halogen-spotter-0.6b): reads tool results |\n";
        let models = parse_doc(text);
        assert_eq!(models[0].name, "halogen-spotter-0.6b");
        assert_eq!(models[0].repository, "halogen-spotter-0.6b");
    }

    #[test]
    fn rows_outside_the_catalog_table_do_not_parse() {
        let text = "| model | repository |\n|---|---|\n| some | prose | row |\n";
        assert_eq!(parse_doc(text).len(), 0);
    }

    #[test]
    fn file_sizes_sum_into_gib() {
        let files = vec![
            UpstreamFile {
                path:   "a.hgn".to_string(),
                size:   536_870_912,
                sha256: None
            },
            UpstreamFile {
                path:   "b.bin".to_string(),
                size:   536_870_912,
                sha256: None
            },
        ];
        assert!((files_gib(&files) - 1.0).abs() < f64::EPSILON);
    }
}
