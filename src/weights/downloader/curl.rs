// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `curl` fallback: the verified walks of the weights and the catalog.
//!
//! Every file lands in a downloader-owned staging directory, is verified
//! there against what the listing states, and is renamed into place only
//! when it matches; a failed or mismatched fetch leaves the destination
//! untouched.

use std::{
    fs::{create_dir_all, read_to_string, remove_dir, remove_file, rename},
    path::{Path, PathBuf}
};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::ladder::{DownloadResult, ProgressCallback};
use crate::{
    error::{AppError, AppResult},
    hash::verify_file_sha256,
    paths::write_atomic,
    weights::{HF_RESOLVE_URL, VISION_FILE, quant_files_for_checkpoint, resolve_url}
};

/// Walk the weights of one checkpoint with the verified fetch: every file
/// lands in a temp beside its destination, is verified there against the
/// catalog, and is renamed into place only when it matches.
///
/// A file already on disk is skipped only when the catalog proves it: its
/// size matches and, when the catalog states a checksum, it hashes to that
/// checksum. A file the catalog states no checksum for is fetched again from
/// byte zero, because the size cannot show that its bytes belong to the
/// listed revision.
///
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
        let identity = ListedIdentity {
            size:   entry.map(|f| f.size),
            sha256: entry.and_then(|f| (!f.sha256.is_empty()).then(|| f.sha256.clone()))
        };
        if proven_on_disk(&dest, &identity).await? {
            if let Some(cb) = &progress
                && let Some(expected) = identity.size
            {
                cb(expected, expected);
            }
            continue;
        }
        let url = format!("{HF_RESOLVE_URL}/{file}");
        if let Some(parent) = dest.parent() {
            create_dir_all(parent)?;
        }
        let temp = temp_for(dir, &file);
        match fetch_verified(&dest, &temp, &url, &identity).await? {
            FetchVerdict::Landed => {}
            FetchVerdict::CurlFailed => {
                return Ok(DownloadResult::Failed(format!("curl failed for {file}")));
            }
            FetchVerdict::SizeMismatch {
                got,
                expected
            } => {
                return Ok(DownloadResult::Failed(format!(
                    "Size mismatch for {file}: got {got}, expected {expected}"
                )));
            }
            FetchVerdict::ChecksumMismatch => {
                return Ok(DownloadResult::Failed(format!(
                    "Checksum mismatch for {file}"
                )));
            }
        }
        if let Some(cb) = &progress
            && let Some(expected) = identity.size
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
        if !curl_download(&dest, &url, true).await? {
            let _ = remove_file(&dest);
            return Ok(DownloadResult::Failed(format!(
                "curl failed for tokenizer {file}"
            )));
        }
    }
    Ok(DownloadResult::Success)
}

/// Copy every catalog file of a repository with the verified fetch.
///
/// A file already on disk is skipped only when the listing proves it: its
/// size matches and, when the listing states a checksum, it hashes to that
/// checksum. A file the listing states no checksum for is fetched again from
/// byte zero. A file downloaded now fails the download when its size or
/// checksum disagrees with the listing, and the destination keeps its old
/// bytes.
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
        let identity = ListedIdentity {
            size:   Some(file.size),
            sha256: file.sha256.clone().filter(|sha| !sha.is_empty())
        };
        if proven_on_disk(&dest, &identity).await? {
            if let Some(cb) = &progress {
                cb(file.size, file.size);
            }
            continue;
        }
        if let Some(parent) = dest.parent() {
            create_dir_all(parent)?;
        }
        let url = resolve_url(repo, "main", &encode_path(&file.path));
        let temp = temp_for(dir, &file.path);
        match fetch_verified(&dest, &temp, &url, &identity).await? {
            FetchVerdict::Landed => {}
            FetchVerdict::CurlFailed => {
                return Ok(DownloadResult::Failed(format!(
                    "curl failed for {}",
                    file.path
                )));
            }
            FetchVerdict::SizeMismatch {
                got,
                expected
            } => {
                return Ok(DownloadResult::Failed(format!(
                    "Size mismatch for {path}: got {got}, expected {expected}",
                    path = file.path
                )));
            }
            FetchVerdict::ChecksumMismatch => {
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

/// What the listing states for one file: its size and, when the listing
/// carries one, its checksum. The identity a temp file must carry to be
/// resumed, and the proof a file on disk must carry to be skipped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ListedIdentity {
    /// The size the listing states, `None` when it carries no entry.
    size:   Option<u64>,
    /// The checksum the listing states, when it carries one.
    sha256: Option<String>
}

/// The outcome of one verified fetch: the temp verified and was renamed
/// into place, or the download failed and the destination stayed untouched.
#[derive(Debug, PartialEq, Eq)]
enum FetchVerdict {
    /// The bytes matched the listed size and, when one was stated, checksum.
    Landed,
    /// curl did not exit successfully; the temp stays for the next resume.
    CurlFailed,
    /// The fetched bytes carry another size than the listing states.
    SizeMismatch { got: u64, expected: u64 },
    /// The fetched bytes hash to another checksum than the listing states.
    ChecksumMismatch
}

/// Whether the file on disk is proven to hold the listed bytes: its size
/// matches, and when the listing states a checksum it hashes to that
/// checksum. A file the listing states no checksum for is never proven —
/// the size cannot show that its bytes belong to the listed revision — so
/// it is fetched again from byte zero.
fn is_proven(dest: &Path, identity: &ListedIdentity) -> bool {
    let Some(size) = identity.size else {
        return false;
    };
    let Ok(meta) = dest.metadata() else {
        return false;
    };
    if meta.len() != size {
        return false;
    }
    let Some(expected) = identity.sha256.as_deref() else {
        return false;
    };
    verify_file_sha256(dest).is_ok_and(|actual| actual == expected)
}

/// Whether the file on disk is proven, on a blocking thread: the checksum
/// read hashes the whole file, and the check runs from code inside the
/// async runtime.
///
/// # Errors
///
/// Returns an error when the blocking task is interrupted.
async fn proven_on_disk(dest: &Path, identity: &ListedIdentity) -> AppResult<bool> {
    let dest = dest.to_path_buf();
    let identity = identity.clone();
    tokio::task::spawn_blocking(move || is_proven(&dest, &identity))
        .await
        .map_err(|_| AppError::Generic {
            message: "the file check was interrupted".to_string()
        })
}

/// The name of the downloader-owned folder the staging trees live in, at
/// the root of the model folder.
const PART_DIR: &str = ".xenon-part";

/// The name of the payload file inside one staging directory.
const PAYLOAD_FILE: &str = "payload";

/// The name of the metadata file inside one staging directory.
const META_FILE: &str = "meta";

/// The path of the temp payload for one listing path: a staging directory
/// keyed by the unchanged relative path inside the downloader-owned
/// namespace, holding the payload and its metadata.
///
/// The unchanged relative path is the guarantee that a valid repository
/// tree cannot collide: two distinct listed paths get distinct staging
/// trees, so a path with a suffix such as `model.hgn.part/config.json`
/// gets its own directory rather than the payload path of `model.hgn`. A
/// repository path that starts with a dot never enters the record, so no
/// staging tree can alias a listed destination either.
pub fn temp_for(dir: &Path, rel: &str) -> PathBuf {
    dir.join(PART_DIR).join(rel).join(PAYLOAD_FILE)
}

/// The path of the metadata file inside the staging directory of `temp`.
pub fn meta_path(temp: &Path) -> PathBuf {
    temp.with_file_name(META_FILE)
}

/// Remove the empty staging directory of one payload, best effort.
///
/// A staging directory left behind by an earlier run is harmless: it is keyed
/// by the listed path it was written for and never becomes another file's
/// payload. Removing it keeps the namespace clean when nothing else occupies
/// it.
fn prune_staging_dir(temp: &Path) {
    if let Some(parent) = temp.parent() {
        let _ = remove_dir(parent);
    }
}

/// Whether the meta beside a temp records the identity the listing states
/// now: only then was the temp written for this revision, and only then may
/// the download resume it.
fn meta_matches(meta: &Path, identity: &ListedIdentity) -> bool {
    read_to_string(meta)
        .ok()
        .and_then(|content| serde_json::from_str::<ListedIdentity>(&content).ok())
        .is_some_and(|stored| stored == *identity)
}

/// Whether a temp may resume: the listing states a nonempty checksum — the
/// revision the temp was written for — the meta beside the temp carries it,
/// and the temp holds fewer bytes than the listing states.
///
/// A temp with no stated checksum never resumes: matching metadata proves
/// only the size, and a same-size change upstream would mix the old prefix
/// with the new suffix past a size check that passes. A temp at the full
/// listed size is not resumed either: curl resumes at that size with a
/// range the server cannot serve — it is verified in place instead.
fn resumable(temp: &Path, identity: &ListedIdentity) -> bool {
    if identity.sha256.is_none() {
        return false;
    }
    let Ok(meta) = temp.metadata() else {
        return false;
    };
    let Some(size) = identity.size else {
        return false;
    };
    meta.len() < size && meta_matches(&meta_path(temp), identity)
}

/// Whether a temp already holds the full listed size: an earlier run
/// completed the download and stopped before the rename. The temp is
/// verified in place and renamed instead of fetched, and only when the
/// listing states the checksum that decides it.
fn temp_complete(temp: &Path, identity: &ListedIdentity) -> bool {
    if identity.sha256.is_none() {
        return false;
    }
    let Some(size) = identity.size else {
        return false;
    };
    temp.metadata().is_ok_and(|meta| meta.len() == size)
}

/// The bytes a temp already stages for one listing path, when the resume
/// checks accept it: a temp at the full listed size stages the whole file
/// and is verified in place, and a shorter temp whose meta ties it to the
/// stated checksum stages its own bytes while the download writes the rest.
/// `None` when no temp stages the file.
///
/// The disk-space estimate reads this so it matches the staging layout:
/// temp bytes are credited only when the same resume checks accept them,
/// and a partial destination — which the staged fetch never consumes — is
/// never credited.
pub fn staged_bytes(dir: &Path, rel: &str, expected: u64, sha256: Option<&str>) -> Option<u64> {
    let identity = ListedIdentity {
        size:   Some(expected),
        sha256: sha256.filter(|sha| !sha.is_empty()).map(str::to_string)
    };
    let temp = temp_for(dir, rel);
    if temp_complete(&temp, &identity) {
        return Some(expected);
    }
    if resumable(&temp, &identity) {
        return temp.metadata().ok().map(|meta| meta.len());
    }
    None
}

/// Verify the bytes a fetch landed in the temp against the identity: the
/// size, and the checksum when the listing states one.
///
/// # Errors
///
/// Returns an error when the temp cannot be read or hashed.
fn verify_landed(temp: &Path, identity: &ListedIdentity) -> AppResult<FetchVerdict> {
    let meta = temp.metadata()?;
    if let Some(expected) = identity.size
        && meta.len() != expected
    {
        return Ok(FetchVerdict::SizeMismatch {
            got: meta.len(),
            expected
        });
    }
    if let Some(expected) = &identity.sha256 {
        let actual = verify_file_sha256(temp)?;
        if actual != *expected {
            return Ok(FetchVerdict::ChecksumMismatch);
        }
    }
    Ok(FetchVerdict::Landed)
}

/// Fetch one file into its downloader-owned temp, verify it there, and
/// rename it into place. A failed or mismatched download leaves `dest`
/// untouched.
///
/// A temp that already holds the full listed size was completed by an
/// earlier run that stopped before the rename: it is verified in place and
/// renamed instead of fetched, because curl resumes at the full size with a
/// range the server cannot serve. A temp that failed verification is
/// discarded and the fetch starts from byte zero. Otherwise the temp
/// resumes only when it was written for the identity the listing states
/// now; a mismatch discards the temp, so corrupted bytes never reach the
/// destination, and the destination is never removed before the download —
/// a failed fetch keeps the working file it replaces.
///
/// # Arguments
///
/// * `dest` — the file the download replaces.
/// * `temp` — the downloader-owned temp the fetch lands in.
/// * `url` — the address the file is fetched from.
/// * `identity` — what the listing states for the file.
///
/// # Errors
///
/// Returns an error when the temp or the meta cannot be written, read, or
/// hashed.
async fn fetch_verified(
    dest: &Path,
    temp: &Path,
    url: &str,
    identity: &ListedIdentity
) -> AppResult<FetchVerdict> {
    let meta_file = meta_path(temp);
    if temp_complete(temp, identity) {
        let verdict = verify_landed(temp, identity)?;
        if verdict == FetchVerdict::Landed {
            rename(temp, dest)?;
            let _ = remove_file(&meta_file);
            prune_staging_dir(temp);
            return Ok(FetchVerdict::Landed);
        }
        let _ = remove_file(temp);
        let _ = remove_file(&meta_file);
    }
    let resume = resumable(temp, identity);
    if !resume {
        let _ = remove_file(temp);
    }
    if let Some(parent) = temp.parent() {
        create_dir_all(parent)?;
    }
    write_atomic(&meta_file, &serde_json::to_string(identity)?)?;
    if !curl_download(temp, url, resume).await? {
        return Ok(FetchVerdict::CurlFailed);
    }
    match verify_landed(temp, identity)? {
        FetchVerdict::Landed => {}
        mismatch => {
            let _ = remove_file(temp);
            let _ = remove_file(&meta_file);
            prune_staging_dir(temp);
            return Ok(mismatch);
        }
    }
    rename(temp, dest)?;
    let _ = remove_file(&meta_file);
    prune_staging_dir(temp);
    Ok(FetchVerdict::Landed)
}

/// Run one `curl` download.
///
/// # Arguments
///
/// * `dest` — the file the download lands in.
/// * `url` — the address the file is fetched from.
/// * `resume` — whether curl continues an existing file at its size; a fresh
///   fetch starts from byte zero.
///
/// # Returns
///
/// `Ok(true)` when curl exited successfully.
///
/// # Errors
///
/// Returns an error when curl cannot be started.
async fn curl_download(dest: &Path, url: &str, resume: bool) -> AppResult<bool> {
    let status = if resume {
        Command::new("curl")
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
            .await?
    } else {
        Command::new("curl")
            .args([
                "-fL",
                "--retry",
                "3",
                "--retry-delay",
                "5",
                "-o",
                &dest.to_string_lossy(),
                url
            ])
            .status()
            .await?
    };
    Ok(status.success())
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{read, write},
        path::Path
    };

    use super::*;

    /// The sha256 of the one-byte file `b"1"`, a known constant the tests
    /// write and verify.
    const ONE_SHA: &str = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b";

    /// A file on disk is proven only when its size matches and, when the
    /// listing states a checksum, it hashes to that checksum: a file with no
    /// listed checksum is never proven, however its size reads.
    #[test]
    fn a_file_is_proven_only_by_size_and_stated_checksum() {
        let dir = tempfile::tempdir().expect("a folder of its own");
        let dest = dir.path().join("model.hgn");
        write(&dest, b"1").expect("the file");
        let proven = ListedIdentity {
            size:   Some(1),
            sha256: Some(ONE_SHA.to_string())
        };
        assert!(
            is_proven(&dest, &proven),
            "the size and checksum both match"
        );
        let wrong_sha = ListedIdentity {
            size:   Some(1),
            sha256: Some(String::from("deadbeef"))
        };
        assert!(
            !is_proven(&dest, &wrong_sha),
            "a wrong checksum is not proven"
        );
        let wrong_size = ListedIdentity {
            size:   Some(2),
            sha256: Some(ONE_SHA.to_string())
        };
        assert!(!is_proven(&dest, &wrong_size), "a wrong size is not proven");
        let no_sha = ListedIdentity {
            size:   Some(1),
            sha256: None
        };
        assert!(
            !is_proven(&dest, &no_sha),
            "a file with no listed checksum is never proven"
        );
    }

    /// The verify step reads the verdict of the landed bytes: the size, and
    /// the checksum when the listing states one.
    #[test]
    fn the_landed_bytes_are_verified_against_the_identity() {
        let dir = tempfile::tempdir().expect("a folder of its own");
        let temp = dir.path().join("model.hgn.part");
        write(&temp, b"1").expect("the temp");
        let identity = ListedIdentity {
            size:   Some(1),
            sha256: Some(ONE_SHA.to_string())
        };
        assert_eq!(
            verify_landed(&temp, &identity).expect("the verify"),
            FetchVerdict::Landed
        );
        let wrong_size = ListedIdentity {
            size:   Some(2),
            sha256: None
        };
        assert_eq!(
            verify_landed(&temp, &wrong_size).expect("the verify"),
            FetchVerdict::SizeMismatch {
                got:      1,
                expected: 2
            }
        );
        let wrong_sha = ListedIdentity {
            size:   Some(1),
            sha256: Some(String::from("deadbeef"))
        };
        assert_eq!(
            verify_landed(&temp, &wrong_sha).expect("the verify"),
            FetchVerdict::ChecksumMismatch
        );
    }

    /// A temp resumes only when the listing states a checksum, its meta
    /// records the identity the listing states now, and it holds fewer bytes
    /// than the listing states. A checksum-free temp never resumes, and a
    /// temp at the full listed size is verified in place, not resumed.
    #[test]
    fn a_temp_resumes_only_for_the_identity_it_was_written_for() {
        let dir = tempfile::tempdir().expect("a folder of its own");
        let temp = dir.path().join("model.hgn.part");
        write(&temp, b"1").expect("the temp");
        let identity = ListedIdentity {
            size:   Some(2),
            sha256: Some(String::from("sha"))
        };
        assert!(
            !resumable(&temp, &identity),
            "no meta means no proof of the revision"
        );
        write(
            meta_path(&temp),
            serde_json::to_string(&identity).expect("the meta")
        )
        .expect("the meta");
        assert!(
            resumable(&temp, &identity),
            "the meta carries the identity and the temp is short"
        );
        let no_sha = ListedIdentity {
            size:   Some(2),
            sha256: None
        };
        assert!(
            !resumable(&temp, &no_sha),
            "a checksum-free temp never resumes"
        );
        let other = ListedIdentity {
            size:   Some(2),
            sha256: Some(String::from("other"))
        };
        assert!(
            !resumable(&temp, &other),
            "another revision starts from zero"
        );
        let full = ListedIdentity {
            size:   Some(1),
            sha256: Some(String::from("sha"))
        };
        write(
            meta_path(&temp),
            serde_json::to_string(&full).expect("the meta")
        )
        .expect("the meta");
        assert!(
            !resumable(&temp, &full),
            "a temp at the full listed size is verified in place, not resumed"
        );
    }

    /// A temp that already holds the full listed size is complete only when
    /// the listing states the checksum that decides it.
    #[test]
    fn a_full_temp_is_complete_only_with_a_listed_checksum() {
        let dir = tempfile::tempdir().expect("a folder of its own");
        let temp = dir.path().join("model.hgn.part");
        write(&temp, b"12").expect("the temp");
        let full = ListedIdentity {
            size:   Some(2),
            sha256: Some(String::from("sha"))
        };
        assert!(
            temp_complete(&temp, &full),
            "the temp holds the listed size"
        );
        let no_sha = ListedIdentity {
            size:   Some(2),
            sha256: None
        };
        assert!(
            !temp_complete(&temp, &no_sha),
            "a checksum-free temp is not treated as complete"
        );
        let short = ListedIdentity {
            size:   Some(3),
            sha256: Some(String::from("sha"))
        };
        assert!(
            !temp_complete(&temp, &short),
            "a short temp is not complete"
        );
    }

    /// The bytes a temp stages for the disk-space estimate: a complete temp
    /// stages the whole file, a resumable temp stages its own bytes, and a
    /// temp the resume checks reject — or a checksum-free listing — stages
    /// nothing.
    #[test]
    fn the_staged_bytes_credit_only_an_accepted_temp() {
        let dir = tempfile::tempdir().expect("a folder of its own");
        let rel = "model.hgn";
        assert_eq!(
            staged_bytes(dir.path(), rel, 4, Some("sha")),
            None,
            "no temp stages nothing"
        );
        let temp = temp_for(dir.path(), rel);
        create_dir_all(temp.parent().expect("the parent")).expect("the dir");
        write(&temp, b"1234").expect("the temp");
        assert_eq!(
            staged_bytes(dir.path(), rel, 4, Some("sha")),
            Some(4),
            "a complete temp stages the whole file"
        );
        write(&temp, b"12").expect("the temp");
        write(
            meta_path(&temp),
            serde_json::to_string(&ListedIdentity {
                size:   Some(4),
                sha256: Some(String::from("sha"))
            })
            .expect("the meta")
        )
        .expect("the meta");
        assert_eq!(
            staged_bytes(dir.path(), rel, 4, Some("sha")),
            Some(2),
            "a resumable temp stages its own bytes"
        );
        assert_eq!(
            staged_bytes(dir.path(), rel, 4, None),
            None,
            "a checksum-free listing stages nothing"
        );
    }

    /// The temp lands in a staging directory keyed by the unchanged relative
    /// path, with the payload and metadata inside it.
    #[test]
    fn the_temp_lands_in_the_downloader_namespace() {
        let dir = Path::new("/models");
        let temp = temp_for(dir, "qwen4-35b-a3b-ht4.hgn");
        assert_eq!(
            temp,
            Path::new("/models/.xenon-part/qwen4-35b-a3b-ht4.hgn/payload")
        );
        let nested = temp_for(dir, "tokenizer/tokenizer.json");
        assert_eq!(
            nested,
            Path::new("/models/.xenon-part/tokenizer/tokenizer.json/payload")
        );
        assert_eq!(
            meta_path(&temp),
            Path::new("/models/.xenon-part/qwen4-35b-a3b-ht4.hgn/meta")
        );
    }

    /// A listing that carries both `model.hgn` and
    /// `model.hgn.part/config.json` gets two separate staging trees, so the
    /// nested path's directory can never become the payload path of the
    /// plain checkpoint.
    #[test]
    fn a_nested_listing_cannot_block_another_listings_payload() {
        let dir = tempfile::tempdir().expect("a folder of its own");
        let nested = temp_for(dir.path(), "model.hgn.part/config.json");
        create_dir_all(nested.parent().expect("the parent")).expect("the dir");
        write(&nested, b"{}").expect("the nested payload");
        let payload = temp_for(dir.path(), "model.hgn");
        create_dir_all(payload.parent().expect("the parent")).expect("the dir");
        write(&payload, b"1234").expect("the payload");
        assert_eq!(read(&payload).expect("the payload"), b"1234");
        assert_eq!(
            meta_path(&payload),
            dir.path().join(".xenon-part/model.hgn/meta")
        );
    }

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
