// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The download entry points and the ladder that tries the methods in order.

use std::{fs::create_dir_all, path::Path, sync::Arc};

use super::{
    curl::{download_repo_with_curl, download_with_curl},
    tools::{download_with_hf_cli, download_with_podman_hf, download_with_uvx_hf}
};
use crate::{
    cli::output::ok,
    error::{AppError, AppResult},
    podman::image_exists_async,
    weights::{HF_REPO_ID, hf_download_excludes}
};

pub type ProgressCallback = Arc<dyn Fn(u64, u64) + Send + Sync>;

/// Download result.
#[derive(Debug, Clone)]
pub enum DownloadResult {
    Success,
    /// A method ran and failed; the message names the tool.
    Failed(String),
    /// No download method is installed.
    NoTool
}

/// Report a download result the way the commands report their outcome.
///
/// # Arguments
///
/// * `label` — what was downloaded, as the messages name it.
/// * `result` — the answer the ladder returned.
///
/// # Errors
///
/// Returns an error when the download failed or no download tool is
/// installed.
pub fn report_download(label: &str, result: DownloadResult) -> AppResult<()> {
    match result {
        DownloadResult::Success => {
            ok(&format!("The {label} are downloaded."));
            Ok(())
        }
        DownloadResult::Failed(reason) => Err(AppError::DownloadFailed {
            file: label.to_string(),
            reason
        }),
        DownloadResult::NoTool => Err(AppError::Generic {
            message: "No download tool found. Install hf, uvx, podman, or curl.".to_string()
        })
    }
}

/// The `curl` fallback the ladder ends with.
///
/// The callers differ only in what the fallback walks: the main model names
/// a checkpoint and the vision flag, a catalog model carries the file list
/// and the repository itself.
enum CurlPlan<'a> {
    /// The main model: quant files, the vision sidecar, the tokenizer.
    Main {
        vision:     bool,
        checkpoint: &'a str
    },
    /// A catalog model: the files the repository publishes.
    Catalog {
        repo:  &'a str,
        files: &'a [crate::registry::upstream::UpstreamFile]
    }
}

/// Run one rung of the ladder, recording its answer as the failure so far.
///
/// # Returns
///
/// `Ok(true)` when the rung answered [`DownloadResult::Success`].
///
/// # Errors
///
/// Returns an error when the rung itself fails.
async fn run_rung(
    failure: &mut DownloadResult,
    run: impl std::future::Future<Output = AppResult<DownloadResult>>
) -> AppResult<bool> {
    *failure = run.await?;
    Ok(matches!(failure, DownloadResult::Success))
}

/// Try the download methods in order until one succeeds.
///
/// The methods are tried in order: the `hf` command on the host, the `hf`
/// command through `uvx`, the `hf` command inside the engine image, and
/// `curl` with a resumable walk of the plan. The first one that works wins.
/// A method that fails or goes silent hands the work to the next one, so a
/// dead connection cannot strand the download. When no method succeeds the
/// answer carries the failure of the last one that ran.
async fn download_with_ladder(
    dir: &Path,
    excludes: &[String],
    image: Option<&str>,
    plan: CurlPlan<'_>,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    create_dir_all(dir)?;
    let mut failure = DownloadResult::NoTool;
    let repo = match &plan {
        CurlPlan::Main {
            ..
        } => HF_REPO_ID,
        CurlPlan::Catalog {
            repo, ..
        } => repo
    };
    if which::which("hf").is_ok()
        && run_rung(
            &mut failure,
            download_with_hf_cli(repo, dir, excludes, progress.clone())
        )
        .await?
    {
        return Ok(failure.clone());
    }
    if which::which("uvx").is_ok()
        && run_rung(
            &mut failure,
            download_with_uvx_hf(repo, dir, excludes, progress.clone())
        )
        .await?
    {
        return Ok(failure.clone());
    }
    if let Some(img) = image
        && which::which("podman").is_ok()
        && image_exists_async(img).await?
        && run_rung(
            &mut failure,
            download_with_podman_hf(repo, dir, img, excludes, progress.clone())
        )
        .await?
    {
        return Ok(failure.clone());
    }
    if which::which("curl").is_ok() {
        return match plan {
            CurlPlan::Main {
                vision,
                checkpoint
            } => download_with_curl(dir, vision, checkpoint, progress).await,
            CurlPlan::Catalog {
                repo,
                files
            } => download_repo_with_curl(dir, repo, files, progress).await
        };
    }
    if matches!(failure, DownloadResult::NoTool) {
        return Err(AppError::Generic {
            message: "No download tool found. Install hf, uvx, podman, or curl.".to_string()
        });
    }
    Ok(failure)
}

/// Download weights using the best available method.
///
/// The methods are tried in order by the download ladder; the main
/// model excludes the files its checkpoint does not read.
///
/// # Arguments
///
/// * `dir` — the folder the weights land in.
/// * `image` — the engine image, used by the method that runs inside it.
/// * `vision` — whether the vision sidecar is needed.
/// * `checkpoint` — the checkpoint file the weights belong to.
/// * `progress` — the callback that receives the progress.
///
/// # Returns
///
/// The result of the method that ran.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn download_weights(
    dir: &Path,
    image: Option<&str>,
    vision: bool,
    checkpoint: &str,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let excludes = hf_download_excludes(vision, checkpoint);
    download_with_ladder(
        dir,
        &excludes,
        image,
        CurlPlan::Main {
            vision,
            checkpoint
        },
        progress
    )
    .await
}

/// Download every file a catalog model publishes into its own repository.
///
/// The methods are tried in the same order as [`download_weights`]. The
/// `hf` methods copy the whole repository; the `curl` fallback walks the
/// catalog file list, resuming what is already on disk and checking the
/// size and the checksum the catalog publishes.
///
/// # Arguments
///
/// * `dir` — the folder the files land in.
/// * `repo` — the weights repository on Hugging Face.
/// * `files` — the files the repository carries, as the catalog lists them.
/// * `image` — the engine image, used by the method that runs inside it.
/// * `progress` — the callback that receives the progress.
///
/// # Errors
///
/// Returns an error when no download tool is available or the folder
/// cannot be created.
pub async fn download_repo(
    dir: &Path,
    repo: &str,
    files: &[crate::registry::upstream::UpstreamFile],
    image: Option<&str>,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    download_with_ladder(
        dir,
        &[],
        image,
        CurlPlan::Catalog {
            repo,
            files
        },
        progress
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_is_ok() {
        assert!(report_download("model files", DownloadResult::Success).is_ok());
    }

    #[test]
    fn failed_download_is_an_error() {
        let result = report_download(
            "model files",
            DownloadResult::Failed("curl failed".to_string())
        );
        assert!(matches!(result, Err(AppError::DownloadFailed { .. })));
    }

    #[test]
    fn missing_tool_is_an_error() {
        let result = report_download("model files", DownloadResult::NoTool);
        assert!(matches!(result, Err(AppError::Generic { .. })));
    }
}
