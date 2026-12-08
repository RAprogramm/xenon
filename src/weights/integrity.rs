// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights integrity verification — SHA256, size floors, checkpoint verification.

use crate::error::AppResult;
use crate::hash::verify_file_sha256;
use crate::weights::{RemoteFileInfo, VISION_FILE, quant_floor_gib};
use std::path::{Path, PathBuf};

/// Verify a checkpoint file against its SHA256.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn verify_checkpoint(path: &Path, expected_sha256: &str) -> AppResult<bool> {
    let actual = verify_file_sha256(path)?;
    Ok(actual == expected_sha256)
}

/// Verify all weights files against remote listing.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn verify_all_weights(
    dir: &Path,
    vision: bool,
    checkpoint: &str,
    remote_table: &[RemoteFileInfo],
) -> AppResult<Vec<VerificationResult>> {
    let mut results = Vec::new();
    let remote_map: std::collections::HashMap<_, _> =
        remote_table.iter().map(|f| (f.path.as_str(), f)).collect();

    let files = crate::weights::quant_files_for_checkpoint(checkpoint);
    for file in files {
        let path = dir.join(&file);
        let result = if let Some(remote) = remote_map.get(file.as_str()) {
            verify_file_against_remote(&path, remote)?
        } else {
            verify_file_local(&path, &file)?
        };
        results.push(result);
    }

    if vision {
        let path = dir.join(VISION_FILE);
        let result = if let Some(remote) = remote_map.get(VISION_FILE) {
            verify_file_against_remote(&path, remote)?
        } else {
            verify_file_local(&path, VISION_FILE)?
        };
        results.push(result);
    }

    Ok(results)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerificationResult {
    Ok {
        file: String,
    },
    Missing {
        file: String,
    },
    SizeMismatch {
        file: String,
        actual: u64,
        expected: u64,
    },
    ChecksumMismatch {
        file: String,
        actual: String,
        expected: String,
    },
    BelowFloor {
        file: String,
        actual: u64,
        floor: u64,
    },
}

fn verify_file_against_remote(
    path: &Path,
    remote: &RemoteFileInfo,
) -> AppResult<VerificationResult> {
    if !path.exists() {
        return Ok(VerificationResult::Missing {
            file: remote.path.clone(),
        });
    }

    let meta = path.metadata()?;
    let actual_size = meta.len();

    if actual_size != remote.size {
        return Ok(VerificationResult::SizeMismatch {
            file: remote.path.clone(),
            actual: actual_size,
            expected: remote.size,
        });
    }

    let actual_sha = verify_file_sha256(path)?;
    if actual_sha != remote.sha256 {
        return Ok(VerificationResult::ChecksumMismatch {
            file: remote.path.clone(),
            actual: actual_sha,
            expected: remote.sha256.clone(),
        });
    }

    Ok(VerificationResult::Ok {
        file: remote.path.clone(),
    })
}

fn verify_file_local(path: &Path, file: &str) -> AppResult<VerificationResult> {
    if !path.exists() {
        return Ok(VerificationResult::Missing {
            file: file.to_string(),
        });
    }

    let meta = path.metadata()?;
    let actual_size = meta.len();
    let floor = quant_floor_gib(file) * 1024 * 1024 * 1024;

    if actual_size == 0 {
        return Ok(VerificationResult::BelowFloor {
            file: file.to_string(),
            actual: 0,
            floor,
        });
    }

    if actual_size < floor {
        return Ok(VerificationResult::BelowFloor {
            file: file.to_string(),
            actual: actual_size,
            floor,
        });
    }

    Ok(VerificationResult::Ok {
        file: file.to_string(),
    })
}

/// Quick freshness check — returns "current", "changed", or None (offline).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn weights_fresh(dir: &Path, vision: bool, checkpoint: &str) -> AppResult<Option<String>> {
    let api = crate::weights::hf_api::HfApi::new();
    let Ok(remote_table) = api.fetch_tree() else {
        return Ok(None);
    };

    let results = verify_all_weights(dir, vision, checkpoint, &remote_table)?;
    let has_errors = results.iter().any(|r| {
        matches!(
            r,
            VerificationResult::Missing { .. }
                | VerificationResult::SizeMismatch { .. }
                | VerificationResult::ChecksumMismatch { .. }
                | VerificationResult::BelowFloor { .. }
        )
    });

    if has_errors {
        Ok(Some("changed".to_string()))
    } else {
        Ok(Some("current".to_string()))
    }
}

/// Checkpoint hash file path for offline verification.
#[must_use]
pub fn checkpoint_hash_file(dir: &std::path::Path) -> PathBuf {
    dir.join("checkpoint.sha256")
}

/// Save checkpoint hash to local file.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn save_checkpoint_hash(dir: &Path, sha256: &str) -> AppResult<()> {
    let path = checkpoint_hash_file(dir);
    std::fs::write(path, sha256)?;
    Ok(())
}

/// Load checkpoint hash from local file.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_checkpoint_hash(dir: &Path) -> AppResult<Option<String>> {
    let path = checkpoint_hash_file(dir);
    if path.exists() {
        Ok(Some(std::fs::read_to_string(path)?.trim().to_string()))
    } else {
        Ok(None)
    }
}

/// Verify checkpoint against saved hash (offline).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn verify_checkpoint_offline(dir: &Path, checkpoint: &str) -> AppResult<bool> {
    let saved = load_checkpoint_hash(dir)?;
    if let Some(expected) = saved {
        let path = dir.join(checkpoint);
        let actual = verify_file_sha256(&path)?;
        Ok(actual == expected)
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weights::CHECKPOINT_FILE_V2;
    use std::fs::File;
    use std::io::Write;
    use tempfile::TempDir;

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

    #[test]
    fn test_verify_checkpoint() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("checkpoint.hgn");
        let mut f = File::create(&file).unwrap();
        f.write_all(b"test data").unwrap();

        let hash = verify_file_sha256(&file).unwrap();
        assert!(verify_checkpoint(&file, &hash).unwrap());
        assert!(!verify_checkpoint(&file, "wrong").unwrap());
    }

    #[test]
    fn test_verification_result_local() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join(CHECKPOINT_FILE_V2);
        let mut f = File::create(&file).unwrap();
        f.write_all(&vec![0u8; 100 * 1024 * 1024]).unwrap(); // 100 MiB (below 55 GiB floor)

        let result = verify_file_local(&file, CHECKPOINT_FILE_V2).unwrap();
        assert!(matches!(result, VerificationResult::BelowFloor { .. }));
    }

    #[test]
    fn test_checkpoint_hash_file() {
        let dir = TempDir::new().unwrap();
        let path = checkpoint_hash_file(dir.path());
        assert!(path.to_string_lossy().ends_with("checkpoint.sha256"));
    }
}
