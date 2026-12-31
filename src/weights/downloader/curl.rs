// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `curl` fallback: the resumable walks of the weights and the catalog.

use std::{
    fs::{create_dir_all, remove_file},
    path::Path
};

use tokio::process::Command;

use super::ladder::{DownloadResult, ProgressCallback};
use crate::{
    error::{AppError, AppResult},
    hash::verify_file_sha256,
    weights::{HF_RESOLVE_URL, VISION_FILE, quant_files_for_checkpoint, resolve_url}
};

/// # Notes
///
/// - The catalog read is synchronous `ureq`; it runs off the async runtime, and
///   a failed read ends the download instead of quietly skipping the size and
///   checksum verification.
pub async fn download_with_curl(
    dir: &Path,
    vision: bool,
    checkpoint: &str,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let api = crate::weights::hf_api::HfApi::new();
    let remote_table = Some(
        tokio::task::spawn_blocking(move || api.fetch_tree())
            .await
            .map_err(|_| AppError::Generic {
                message: "the catalog read was interrupted".to_string()
            })??
    );
    let files = quant_files_for_checkpoint(checkpoint);
    let mut all_files = files;
    if vision {
        all_files.push(VISION_FILE.to_string());
    }
    for file in all_files {
        let dest = dir.join(&file);
        let entry = remote_table
            .as_ref()
            .and_then(|t| t.iter().find(|f| f.path == file));
        let expected_size = entry.map(|f| f.size);
        if let Some(expected) = expected_size
            && dest.exists()
            && let Ok(meta) = dest.metadata()
            && meta.len() == expected
        {
            if let Some(cb) = &progress {
                cb(expected, expected);
            }
            continue;
        }
        let url = format!("{HF_RESOLVE_URL}/{file}");
        if let Some(parent) = dest.parent() {
            create_dir_all(parent)?;
        }
        if !curl_download(&dest, &url).await? {
            return Ok(DownloadResult::Failed(format!("curl failed for {file}")));
        }
        if let Some(expected) = expected_size
            && let Ok(meta) = dest.metadata()
            && meta.len() != expected
        {
            return Ok(DownloadResult::Failed(format!(
                "Size mismatch for {file}: got {got}, expected {expected}",
                got = meta.len()
            )));
        }
        if let Some(expected_sha) = entry.map(|f| f.sha256.as_str()) {
            let actual = tokio::task::spawn_blocking(move || verify_file_sha256(&dest))
                .await
                .map_err(|_| AppError::Generic {
                    message: "the checksum read was interrupted".to_string()
                })??;
            if actual != expected_sha {
                return Ok(DownloadResult::Failed(format!(
                    "Checksum mismatch for {file}"
                )));
            }
        }
        if let Some(cb) = &progress
            && let Some(expected) = expected_size
        {
            cb(expected, expected);
        }
    }
    for file in crate::weights::TOKENIZER_FILES {
        let dest = dir.join(file);
        if dest.exists() && dest.metadata().is_ok_and(|m| m.len() > 0) {
            continue;
        }
        let url = format!("{HF_RESOLVE_URL}/{file}");
        if let Some(parent) = dest.parent() {
            create_dir_all(parent)?;
        }
        if !curl_download(&dest, &url).await? {
            let _ = remove_file(&dest);
            return Ok(DownloadResult::Failed(format!(
                "curl failed for tokenizer {file}"
            )));
        }
    }
    Ok(DownloadResult::Success)
}

/// Copy every catalog file of a repository with a resumable `curl`.
///
/// A file already on disk at the catalog size is skipped without further
/// checks. A file downloaded now fails the download when its size or
/// checksum disagrees with the catalog.
///
/// A listing path that is empty, absolute, a Windows drive or UNC form,
/// or carries a `..` component is refused before it reaches the sink:
/// the download fails instead of writing outside the model folder. The
/// fetch URL percent-encodes every path segment, so a file name cannot
/// steer the query with `?` or `#`.
pub async fn download_repo_with_curl(
    dir: &Path,
    repo: &str,
    files: &[crate::registry::upstream::UpstreamFile],
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    for file in files {
        if !is_safe_listing_path(&file.path) {
            return Ok(DownloadResult::Failed(format!(
                "Unsafe listing path refused: {}",
                file.path
            )));
        }
        let dest = dir.join(&file.path);
        if dest.metadata().is_ok_and(|meta| meta.len() == file.size) {
            continue;
        }
        if let Some(parent) = dest.parent() {
            create_dir_all(parent)?;
        }
        let url = resolve_url(repo, "main", &encode_path(&file.path));
        if !curl_download(&dest, &url).await? {
            return Ok(DownloadResult::Failed(format!(
                "curl failed for {}",
                file.path
            )));
        }
        let meta = dest.metadata()?;
        if meta.len() != file.size {
            return Ok(DownloadResult::Failed(format!(
                "Size mismatch for {path}: got {got}, expected {size}",
                path = file.path,
                got = meta.len(),
                size = file.size
            )));
        }
        if let Some(expected) = &file.sha256 {
            let actual = tokio::task::spawn_blocking(move || verify_file_sha256(&dest))
                .await
                .map_err(|_| AppError::Generic {
                    message: "the checksum read was interrupted".to_string()
                })??;
            if actual != *expected {
                return Ok(DownloadResult::Failed(format!(
                    "Checksum mismatch for {}",
                    file.path
                )));
            }
        }
        if let Some(cb) = &progress {
            cb(file.size, file.size);
        }
    }
    Ok(DownloadResult::Success)
}

/// Whether a remote listing path is safe to join onto the model folder.
///
/// The path must be non-empty, relative, carry no `..` component, and
/// not be a Windows drive (`C:`) or UNC (`\\`) form, so the joined
/// destination stays inside the model folder.
fn is_safe_listing_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return false;
    }
    !path.split(['/', '\\']).any(|component| component == "..")
}

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// Percent-encode a listing path for a URL: each `/`-separated segment
/// keeps only the unreserved characters and turns every other byte into
/// `%XX`, so a name cannot steer the query with `?` or `#`.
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

/// Run one resumable `curl` download.
///
/// # Arguments
///
/// * `dest` — the file the download lands in.
/// * `url` — the address the file is fetched from.
///
/// # Returns
///
/// `Ok(true)` when curl exited successfully.
///
/// # Errors
///
/// Returns an error when curl cannot be started.
async fn curl_download(dest: &Path, url: &str) -> AppResult<bool> {
    let status = Command::new("curl")
        .args([
            "-fL",
            "-C",
            "-",
            "--retry",
            "3",
            "--retry-delay",
            "5",
            "-o",
            &dest.to_string_lossy(),
            url
        ])
        .status()
        .await?;
    Ok(status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_listing_paths_are_refused() {
        assert!(!is_safe_listing_path(""));
        assert!(!is_safe_listing_path("/etc/passwd"));
        assert!(!is_safe_listing_path("../escape"));
        assert!(!is_safe_listing_path("a/../../escape"));
        assert!(!is_safe_listing_path("C:\\Windows\\system32"));
        assert!(!is_safe_listing_path("\\\\server\\share"));
    }

    #[test]
    fn an_ordinary_nested_path_is_accepted_and_encoded() {
        assert!(is_safe_listing_path("a/b.safetensors"));
        assert_eq!(
            encode_path("sub dir/model quant?.gguf"),
            "sub%20dir/model%20quant%3F.gguf"
        );
        assert_eq!(
            resolve_url("org/repo", "main", &encode_path("sub dir/f?.txt")),
            "https://huggingface.co/org/repo/resolve/main/sub%20dir/f%3F.txt"
        );
    }
}
