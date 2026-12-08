// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Shared SHA256 hashing utilities.

use sha2::Digest;
use std::io::Read;
use std::path::Path;

const BUFFER_SIZE: usize = 1 << 20;

/// Verify any file's SHA256 and return hex-encoded hash.
///
/// Reads the file in 1 MiB chunks and returns the lowercase hex digest of its
/// contents.
///
/// # Arguments
///
/// * `path` — the file to read.
///
/// # Returns
///
/// The lowercase hex digest of the file.
///
/// # Errors
///
/// Returns an error when the file cannot be opened or read.
pub fn verify_file_sha256(path: &Path) -> crate::error::AppResult<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; BUFFER_SIZE];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}
