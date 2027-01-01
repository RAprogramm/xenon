// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The download entry points and the ladder that tries the methods in
//! order. The ladder runs inside one `download` span, so the journal
//! records the start and the end of every download with the repository
//! and the checkpoint it names.

use std::{fs::create_dir_all, path::Path, sync::Arc};

use tracing::Instrument;

use super::{
    curl::{download_repo_with_curl, download_with_curl},
    tools::{download_with_hf_cli, download_with_podman_hf, download_with_uvx_hf}
};
use crate::{
    cli::output::{have, ok},
    error::{AppError, AppResult},
    podman::image_exists_async,
    weights::{
        HF_REPO_ID, VISION_FILE, hf_download_excludes, quant_files_for_checkpoint,
        sizes::{expected_size, missing_bytes},
        space::{self, Room, free_space, room_check}
    }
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
        DownloadResult::NoTool => Err(AppError::ToolNotFound {
            tools: "hf, uvx, podman, or curl".to_string()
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

/// Refuse a download the weights filesystem cannot hold.
///
/// The check reads the free bytes before the download starts and compares
/// them with the bytes the download still writes. When the room is short
/// the refusal names the bytes needed and the bytes free, and nothing
/// downloads.
///
/// # Returns
///
/// The bytes the download still writes, when the room fits.
///
/// # Errors
///
/// Returns an error when the filesystem cannot be read or the room is
/// short.
fn check_room(dir: &Path, plan: &CurlPlan<'_>) -> AppResult<u64> {
    let (free, place) = free_space(dir)?;
    let needed = needed_bytes(dir, plan);
    let room = room_check(needed, free);
    match room {
        Room::Fits => Ok(needed),
        Room::Short {
            needed,
            free
        } => Err(AppError::InsufficientResources {
            resource: format!("disk space on {}", place.display()),
            have:     space::gib_u64(free),
            need:     space::gib_u64(needed)
        })
    }
}

/// The bytes the download still writes: every file the plan names, less the
/// bytes a downloader-owned temp already stages for it.
fn needed_bytes(dir: &Path, plan: &CurlPlan<'_>) -> u64 {
    match plan {
        CurlPlan::Main {
            vision,
            checkpoint
        } => {
            let mut files = quant_files_for_checkpoint(checkpoint);
            if *vision {
                files.push(VISION_FILE.to_string());
            }
            files
                .iter()
                .map(|file| missing_bytes(dir, file, expected_size(None, file), None))
                .sum()
        }
        CurlPlan::Catalog {
            files, ..
        } => files
            .iter()
            .map(|file| missing_bytes(dir, &file.path, file.size, file.sha256.as_deref()))
            .sum()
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
    if !matches!(failure, DownloadResult::Success) {
        tracing::debug!(reason = ?failure, "a download method failed and the ladder moves on");
    }
    Ok(matches!(failure, DownloadResult::Success))
}

/// The repository the plan downloads from, and the checkpoint when the plan
/// is the main model's.
const fn plan_identity<'a>(plan: &CurlPlan<'a>) -> (&'a str, Option<&'a str>) {
    match plan {
        CurlPlan::Main {
            checkpoint, ..
        } => (HF_REPO_ID, Some(checkpoint)),
        CurlPlan::Catalog {
            repo, ..
        } => (*repo, None)
    }
}

/// Try the download methods in order until one succeeds.
///
/// The whole ladder runs inside one `download` span, so the journal records
/// the start and the end of every download with the repository and the
/// checkpoint it names.
async fn download_with_ladder(
    dir: &Path,
    excludes: &[String],
    image: Option<&str>,
    plan: CurlPlan<'_>,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let (repo, checkpoint) = plan_identity(&plan);
    let span = checkpoint.map_or_else(
        || tracing::info_span!("download", repo = %repo),
        |checkpoint| tracing::info_span!("download", repo = %repo, checkpoint = %checkpoint)
    );
    run_ladder(dir, excludes, image, plan, progress)
        .instrument(span)
        .await
}

/// The ladder itself: the room check, then the methods in order.
///
/// The room check runs before any method starts: a download the weights
/// filesystem cannot hold is refused there, and nothing downloads. The
/// methods are tried in order: the `hf` command on the host, the `hf`
/// command through `uvx`, the `hf` command inside the engine image, and
/// `curl` with a resumable walk of the plan. The first one that works wins.
/// A method that fails or goes silent hands the work to the next one, so a
/// dead connection cannot strand the download. When no method succeeds the
/// answer carries the failure of the last one that ran.
async fn run_ladder(
    dir: &Path,
    excludes: &[String],
    image: Option<&str>,
    plan: CurlPlan<'_>,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let needed = check_room(dir, &plan)?;
    create_dir_all(dir)?;
    let mut failure = DownloadResult::NoTool;
    let (repo, _) = plan_identity(&plan);
    tracing::info!(repo = %repo, bytes = needed, "the weights download begins");
    if have("hf")
        && run_rung(
            &mut failure,
            download_with_hf_cli(repo, dir, excludes, progress.clone())
        )
        .await?
    {
        return Ok(failure.clone());
    }
    if have("uvx")
        && run_rung(
            &mut failure,
            download_with_uvx_hf(repo, dir, excludes, progress.clone())
        )
        .await?
    {
        return Ok(failure.clone());
    }
    if let Some(img) = image
        && have("podman")
        && image_exists_async(img).await?
        && run_rung(
            &mut failure,
            download_with_podman_hf(repo, dir, img, excludes, progress.clone())
        )
        .await?
    {
        return Ok(failure.clone());
    }
    if have("curl") {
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
        return Err(AppError::ToolNotFound {
            tools: "hf, uvx, podman, or curl".to_string()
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
/// Returns an error when the operation fails, or when the filesystem that
/// holds the folder has less free space than the download needs.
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
/// Returns an error when no download tool is available, the folder cannot
/// be created, or the filesystem that holds the folder has less free space
/// than the download needs.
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
        assert!(matches!(result, Err(AppError::ToolNotFound { .. })));
    }

    #[test]
    fn the_main_plan_names_the_repository_and_the_checkpoint() {
        let plan = CurlPlan::Main {
            vision:     false,
            checkpoint: "ht43"
        };
        assert_eq!(plan_identity(&plan), (HF_REPO_ID, Some("ht43")));
    }

    #[test]
    fn the_catalog_plan_names_the_repository_only() {
        let plan = CurlPlan::Catalog {
            repo:  "org/model",
            files: &[]
        };
        assert_eq!(plan_identity(&plan), ("org/model", None));
    }
}
