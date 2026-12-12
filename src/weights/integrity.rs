// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights integrity verification — SHA256 and checkpoint verification.

use std::path::{Path, PathBuf};

use crate::{error::AppResult, hash::verify_file_sha256};

/// Verify a checkpoint file against its SHA256.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn verify_checkpoint(path: &Path, expected_sha256: &str) -> AppResult<bool> {
    let actual = verify_file_sha256(path)?;
    Ok(actual == expected_sha256)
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
    use std::{fs::File, io::Write};

    use tempfile::TempDir;

    use super::*;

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
    fn test_checkpoint_hash_file() {
        let dir = TempDir::new().unwrap();
        let path = checkpoint_hash_file(dir.path());
        assert!(path.to_string_lossy().ends_with("checkpoint.sha256"));
    }
}
