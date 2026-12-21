// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU model check and fetch operations.

use tokio::io::AsyncWriteExt;

use crate::{
    cli::output::{scheme, warn},
    config::Config,
    error::{AppError, AppResult},
    hash::verify_file_sha256,
    npu::{configured_npu_ids, manifest::load_manifest, print_model_check_results},
    registry::npu::npu_dir,
    weights::resolve_url
};

/// Whether a resumed request returned the whole file instead of the requested
/// range.
#[must_use]
const fn must_restart_download(resume_from: u64, status: u16) -> bool {
    resume_from > 0 && status == 200
}

/// The model ids to act on: the ones named, or every configured id.
///
/// # Errors
///
/// Returns an error when no id is named anywhere.
fn target_ids(config: &Config, ids: &[String]) -> AppResult<Vec<String>> {
    let resolved = if ids.is_empty() {
        configured_npu_ids(config)
    } else {
        ids.to_vec()
    };
    if resolved.is_empty() {
        return Err(AppError::Generic {
            message: "Nothing named: put HALOGEN_NPU_MODELS in config.env or pass the ids."
                .to_string()
        });
    }
    Ok(resolved)
}

/// Check NPU models against manifest.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn check_npu_models(config: &Config, ids: &[String]) -> AppResult<()> {
    let colors = scheme();
    let target_ids = target_ids(config, ids)?;
    let npu_dir = npu_dir();
    let results = {
        let _spin = crate::cli::spinner::Spinner::start("Checking the NPU models...");
        let manifest = load_manifest(config).await?;
        manifest.check_models(&target_ids, &npu_dir)
    };
    println!("Files under {}", npu_dir.display());
    let bad: Vec<_> = results
        .iter()
        .filter(|r| r.missing > 0 || r.wrong > 0)
        .collect();
    print_model_check_results(&results, colors, 0);
    if !bad.is_empty() {
        let names: Vec<_> = bad.iter().map(|r| r.id.clone()).collect();
        println!();
        println!(
            "Not on disk as the image demands: {}. Run: `xenon model npu fetch`",
            names.join(", ")
        );
        return Err(AppError::Generic {
            message: "NPU models incomplete".to_string()
        });
    }
    println!();
    println!("Every named model is here at the size and checksum the image expects.");
    Ok(())
}

/// Fetch missing/incorrect NPU model files.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn fetch_npu_models(config: &Config, ids: &[String]) -> AppResult<()> {
    let target_ids = target_ids(config, ids)?;
    let manifest = load_manifest(config).await?;
    let npu_dir = npu_dir();
    let tasks = manifest.files_to_fetch(&target_ids, &npu_dir);
    if tasks.is_empty() {
        return Ok(());
    }
    println!(
        "\nFetching {} file(s) into {} ...",
        tasks.len(),
        npu_dir.display()
    );
    let mut failed: Vec<&crate::registry::npu::FetchTask> = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        println!(
            "  {}/{} {}/{}",
            index + 1,
            tasks.len(),
            task.model_id,
            task.path
        );
        if !fetch_one(task).await? {
            failed.push(task);
        }
    }
    if !failed.is_empty() {
        println!();
        warn(&format!(
            "{} of {} files came back wrong — trying again",
            failed.len(),
            tasks.len()
        ));
        for task in failed {
            fetch_one(task).await?;
        }
    }
    println!();
    check_npu_models(config, &target_ids).await?;
    Ok(())
}

/// Download one file and check it.
///
/// # Arguments
///
/// * `task` — the file the manifest asks for.
///
/// # Returns
///
/// `Ok(true)` when the file arrived whole and matches its checksum.
///
/// # Errors
///
/// Returns an error when the download fails.
async fn fetch_one(task: &crate::registry::npu::FetchTask) -> AppResult<bool> {
    if let Some(parent) = task.dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let url = resolve_url(&task.repo, &task.revision, &task.path);
    let part_path = task.dest.with_extension("part");
    let client = reqwest::Client::builder().build()?;
    let mut resume_from = part_path.metadata().map_or(0_u64, |meta| meta.len());
    if resume_from >= task.size {
        tokio::fs::remove_file(&part_path).await.ok();
        resume_from = 0;
    }
    let mut response = loop {
        let mut req = client.get(&url);
        if resume_from > 0 {
            req = req.header("Range", format!("bytes={resume_from}-"));
        }
        let candidate = req.send().await?;
        if candidate.status().as_u16() == 416 {
            tokio::fs::remove_file(&part_path).await.ok();
            resume_from = 0;
            continue;
        }
        break candidate;
    };
    let status = response.status();
    if !status.is_success() && status.as_u16() != 206 {
        eprintln!("  failed {}/{}: HTTP {}", task.model_id, task.path, status);
        return Ok(false);
    }
    let mut options = tokio::fs::OpenOptions::new();
    options.create(true).write(true);
    if must_restart_download(resume_from, status.as_u16()) {
        options.truncate(true);
    } else {
        options.append(true);
    }
    let mut file = options.open(&part_path).await?;
    loop {
        let chunk = tokio::time::timeout(std::time::Duration::from_secs(120), response.chunk())
            .await
            .map_err(|_| AppError::Generic {
                message: format!("the download of {} stalled", task.path)
            })??;
        let Some(chunk) = chunk else {
            break;
        };
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    let meta = tokio::fs::metadata(&part_path).await?;
    if meta.len() != task.size {
        eprintln!(
            "  wrong size {}/{}: {} of {}",
            task.model_id,
            task.path,
            meta.len(),
            task.size
        );
        tokio::fs::remove_file(&part_path).await.ok();
        return Ok(false);
    }
    let part_for_sha = part_path.clone();
    let actual_sha = tokio::task::spawn_blocking(move || verify_file_sha256(&part_for_sha))
        .await
        .map_err(|_| AppError::Generic {
            message: "the checksum read was interrupted".to_string()
        })??;
    if actual_sha != task.sha256 {
        eprintln!("  wrong checksum {}/{}", task.model_id, task.path);
        tokio::fs::remove_file(&part_path).await.ok();
        return Ok(false);
    }
    tokio::fs::rename(&part_path, &task.dest).await?;
    println!("  downloaded and verified: {}/{}", task.model_id, task.path);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resumed_download_restarts_only_on_full_response() {
        assert!(!must_restart_download(0, 200));
        assert!(!must_restart_download(1024, 206));
        assert!(!must_restart_download(1024, 404));
        assert!(must_restart_download(1024, 200));
    }

    #[test]
    fn test_verify_file_sha256() {
        use std::{fs::File, io::Write};

        use tempfile::TempDir;
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("test.txt");
        let mut f = File::create(&file).unwrap();
        f.write_all(b"hello world").unwrap();
        let hash = verify_file_sha256(&file).unwrap();
        assert_eq!(
            hash,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
    }
}
