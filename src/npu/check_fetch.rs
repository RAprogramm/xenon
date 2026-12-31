// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! NPU model check and fetch operations.

use std::{path::PathBuf, time::Duration};

use tokio::io::AsyncWriteExt;

use crate::{
    cli::output::warn,
    config::Config,
    error::{AppError, AppResult},
    hash::verify_file_sha256,
    npu::{checked_on_disk, configured_npu_ids, manifest::load_manifest},
    registry::npu::{FetchTask, ModelCheckResult, npu_dir},
    weights::resolve_url
};

/// The result of checking the named models against the manifest.
#[derive(Debug)]
pub struct CheckReport {
    /// The folder the files belong under.
    pub dir:        PathBuf,
    /// One result per named model, in the order asked for.
    pub results:    Vec<ModelCheckResult>,
    /// The ids whose files are missing or wrong.
    pub incomplete: Vec<String>
}

/// What one fetch attempt did.
#[derive(Debug)]
pub enum FetchOutcome {
    /// The model and path of the file that arrived whole.
    Downloaded {
        /// The model id.
        model: String,
        /// The path inside the model.
        path:  String
    },
    /// The file failed with the reason to show.
    Failed(String)
}

/// What fetching the missing files did.
#[derive(Debug)]
pub struct FetchReport {
    /// The result of the check after the fetch.
    pub check:        CheckReport,
    /// The folder the files belong under.
    pub dir:          PathBuf,
    /// The number of files the manifest asked for.
    pub total:        usize,
    /// The model and path of every file downloaded and verified.
    pub downloaded:   Vec<(String, String)>,
    /// The files that failed on the first try.
    pub failed_first: Vec<String>,
    /// How many files were retried.
    pub retried:      usize
}

/// Whether a resumed request returned the whole file instead of the requested
/// range.
#[must_use]
const fn must_restart_download(resume_from: u64, status: u16) -> bool {
    resume_from > 0 && status == 200
}

/// How long the connect phase of a download may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// The most times one file restarts from zero on a range refusal.
const RANGE_RESTART_LIMIT: u8 = 2;

/// The shared client: a connection that never answers is dropped.
fn download_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(Duration::from_mins(30))
        .build()
        .map_err(|error| AppError::Generic {
            message: format!("the download client did not build: {error}")
        })
}

/// Send one ranged or plain download request.
///
/// A 416 restarts the file from zero, at most [`RANGE_RESTART_LIMIT`]
/// times; a server that keeps refusing ends the attempt instead of
/// spinning forever.
///
/// # Errors
///
/// Returns an error when the connection fails or the restarts run out.
async fn send_download(
    client: &reqwest::Client,
    url: &str,
    part_path: &std::path::Path,
    resume_from: &mut u64
) -> AppResult<reqwest::Response> {
    for attempt in 0..=RANGE_RESTART_LIMIT {
        let mut req = client.get(url);
        if *resume_from > 0 {
            req = req.header("Range", format!("bytes={resume_from}-"));
        }
        let candidate = req.send().await?;
        if candidate.status().as_u16() != 416 {
            return Ok(candidate);
        }
        tokio::fs::remove_file(part_path).await.ok();
        *resume_from = 0;
        if attempt == RANGE_RESTART_LIMIT {
            return Ok(candidate);
        }
    }
    unreachable!("the restart loop always breaks")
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
        return Err(AppError::InvalidArgument {
            details: "Nothing named: put HALOGEN_NPU_MODELS in config.env or pass the ids."
                .to_string()
        });
    }
    Ok(resolved)
}

/// The most times one download attempt tries the connection before the
/// attempt fails: a server that never accepts gives up after a bounded
/// wait instead of retrying forever.
const FETCH_ATTEMPTS: u8 = 3;

/// Download one file, retrying a failed connection up to
/// [`FETCH_ATTEMPTS`] times with an increasing pause between tries.
///
/// # Errors
///
/// Returns an error only when the directory cannot be created.
async fn fetch_with_retry(task: &FetchTask) -> AppResult<FetchOutcome> {
    let mut pause = 1_u64;
    for attempt in 0..FETCH_ATTEMPTS {
        match fetch_one(task).await {
            Ok(outcome) => return Ok(outcome),
            Err(error) if attempt + 1 < FETCH_ATTEMPTS => {
                warn(&format!(
                    "  download attempt {} of {FETCH_ATTEMPTS} failed: {error}",
                    attempt + 1
                ));
                tokio::time::sleep(Duration::from_secs(pause)).await;
                pause *= 2;
            }
            Err(error) => return Err(error)
        }
    }
    unreachable!("the attempt loop always answers")
}

/// Check NPU models against manifest.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn check_npu_models(config: &Config, ids: &[String]) -> AppResult<CheckReport> {
    let target_ids = target_ids(config, ids)?;
    let dir = npu_dir();
    let results = checked_on_disk(config, &target_ids).await?;
    let incomplete: Vec<String> = results
        .iter()
        .filter(|result| result.missing > 0 || result.wrong > 0)
        .map(|result| result.id.clone())
        .collect();
    Ok(CheckReport {
        dir,
        results,
        incomplete
    })
}

/// Fetch missing/incorrect NPU model files.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn fetch_npu_models(config: &Config, ids: &[String]) -> AppResult<FetchReport> {
    let target_ids = target_ids(config, ids)?;
    let manifest = load_manifest(config).await?;
    let dir = npu_dir();
    let tasks = manifest.files_to_fetch(&target_ids, &dir);
    let total = tasks.len();
    if tasks.is_empty() {
        return Ok(FetchReport {
            check: check_npu_models(config, &target_ids).await?,
            dir,
            total,
            downloaded: Vec::new(),
            failed_first: Vec::new(),
            retried: 0
        });
    }
    let mut downloaded = Vec::new();
    let mut failed_first = Vec::new();
    let mut failed_tasks = Vec::new();
    for task in &tasks {
        match fetch_with_retry(task).await? {
            FetchOutcome::Downloaded {
                model,
                path
            } => downloaded.push((model, path)),
            FetchOutcome::Failed(note) => {
                failed_first.push(note);
                failed_tasks.push(task);
            }
        }
    }
    let retried = failed_tasks.len();
    if retried > 0 {
        for task in failed_tasks {
            if let FetchOutcome::Downloaded {
                model,
                path
            } = fetch_one(task).await?
            {
                downloaded.push((model, path));
            }
        }
    }
    let check = check_npu_models(config, &target_ids).await?;
    Ok(FetchReport {
        check,
        dir,
        total,
        downloaded,
        failed_first,
        retried
    })
}

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// Whether a manifest file path is safe to write under the model folder.
///
/// The manifest is remote content: the file paths arrive here exactly as
/// the parsed text carries them, with no constraint upstream. The path
/// must be non-empty, relative, carry no `..` component, and not be a
/// Windows drive (`C:`) or UNC (`\\`) form, so the joined destination
/// stays inside the model folder — the gate the model download sink
/// applies to remote listing paths.
fn is_safe_task_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return false;
    }
    !path.split(['/', '\\']).any(|component| component == "..")
}

/// Percent-encode a task path for the fetch URL: each `/`-separated
/// segment keeps only the unreserved characters and turns every other
/// byte into `%XX`, so a manifest name cannot steer the query with `?`
/// or `#`.
fn encode_path(path: &str) -> String {
    let mut encoded = String::with_capacity(path.len());
    for segment in path.split('/') {
        if !encoded.is_empty() {
            encoded.push('/');
        }
        for byte in segment.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                encoded.push(char::from(byte));
            } else {
                encoded.push('%');
                encoded.push(HEX_DIGITS[usize::from(byte >> 4)] as char);
                encoded.push(HEX_DIGITS[usize::from(byte & 0x0F)] as char);
            }
        }
    }
    encoded
}

/// Download one file and check it.
///
/// A manifest path that is not safe to write under the model folder is
/// refused before any directory is created or request sent, so the
/// refusal fails the fetch through [`FetchOutcome::Failed`], never a
/// silent skip.
///
/// # Arguments
///
/// * `task` — the file the manifest asks for.
///
/// # Returns
///
/// [`FetchOutcome::Downloaded`] when the file arrived whole and matches its
/// checksum, [`FetchOutcome::Failed`] with the reason otherwise.
///
/// # Errors
///
/// Returns an error when the download fails.
async fn fetch_one(task: &FetchTask) -> AppResult<FetchOutcome> {
    if !is_safe_task_path(&task.path) {
        return Ok(FetchOutcome::Failed(format!(
            "  unsafe path refused {model}/{path}: it must stay inside the model folder",
            model = task.model_id,
            path = task.path
        )));
    }
    if let Some(parent) = task.dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let url = resolve_url(&task.repo, &task.revision, &encode_path(&task.path));
    let part_path = task.dest.with_extension("part");
    let client = download_client()?;
    let mut resume_from = part_path.metadata().map_or(0_u64, |meta| meta.len());
    if resume_from >= task.size {
        tokio::fs::remove_file(&part_path).await.ok();
        resume_from = 0;
    }
    let mut response = send_download(&client, &url, &part_path, &mut resume_from).await?;
    let status = response.status();
    if !status.is_success() && status.as_u16() != 206 {
        return Ok(FetchOutcome::Failed(format!(
            "  failed {model}/{path}: HTTP {status}",
            model = task.model_id,
            path = task.path,
            status = status
        )));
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
            .map_err(|_| AppError::DownloadFailed {
                file:   task.path.clone(),
                reason: "the download stalled".to_string()
            })??;
        let Some(chunk) = chunk else {
            break;
        };
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    let meta = tokio::fs::metadata(&part_path).await?;
    if meta.len() != task.size {
        tokio::fs::remove_file(&part_path).await.ok();
        return Ok(FetchOutcome::Failed(format!(
            "  wrong size {model}/{path}: {got} of {expected}",
            model = task.model_id,
            path = task.path,
            got = meta.len(),
            expected = task.size
        )));
    }
    let part_for_sha = part_path.clone();
    let actual_sha = tokio::task::spawn_blocking(move || verify_file_sha256(&part_for_sha))
        .await
        .map_err(|_| AppError::Generic {
            message: "the checksum read was interrupted".to_string()
        })??;
    if actual_sha != task.sha256 {
        tokio::fs::remove_file(&part_path).await.ok();
        return Ok(FetchOutcome::Failed(format!(
            "  wrong checksum {}/{}",
            task.model_id, task.path
        )));
    }
    tokio::fs::rename(&part_path, &task.dest).await?;
    Ok(FetchOutcome::Downloaded {
        model: task.model_id.clone(),
        path:  task.path.clone()
    })
}

#[cfg(test)]
mod tests {
    use std::{fs::File, io::Write};

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn test_resumed_download_restarts_only_on_full_response() {
        assert!(!must_restart_download(0, 200));
        assert!(!must_restart_download(1024, 206));
        assert!(!must_restart_download(1024, 404));
        assert!(must_restart_download(1024, 200));
    }

    #[test]
    fn unsafe_manifest_paths_are_refused_and_safe_paths_encoded() {
        assert!(!is_safe_task_path(""));
        assert!(!is_safe_task_path("/etc/passwd"));
        assert!(!is_safe_task_path("../escape"));
        assert!(!is_safe_task_path("a/../../escape"));
        assert!(!is_safe_task_path("C:\\Windows\\system32"));
        assert!(is_safe_task_path("sub dir/model quant.gguf"));
        assert_eq!(
            resolve_url(
                "org/repo",
                "main",
                &encode_path("sub dir/model quant?.gguf")
            ),
            "https://huggingface.co/org/repo/resolve/main/sub%20dir/model%20quant%3F.gguf"
        );
    }

    #[test]
    fn test_verify_file_sha256() {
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
