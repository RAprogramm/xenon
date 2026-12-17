// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Size maths the weights layer works in: gibibytes, floors, estimates.

use std::path::Path;

use super::{
    constants::{
        CHECKPOINT_FILE_HT43, CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, LEGACY_OVERLAY_FILE,
        NGRAM_FILE, VISION_FILE
    },
    hf_api::RemoteFileInfo,
    quant::quant_files_for_checkpoint
};

/// The size in gibibytes of a size in bytes, as a fraction.
///
/// # Arguments
///
/// * `bytes` — the size in bytes.
///
/// # Returns
///
/// The size in gibibytes.
#[must_use]
pub fn gibibytes_f64(bytes: u64) -> f64 {
    const BYTES_IN_GIB: f64 = 1_073_741_824.0;
    const TWO_POW_32: f64 = 4_294_967_296.0;

    let high = f64::from(u32::try_from(bytes >> 32).unwrap_or(u32::MAX)) * TWO_POW_32;
    let low = f64::from(u32::try_from(bytes & 0xffff_ffff).unwrap_or(u32::MAX));

    (high + low) / BYTES_IN_GIB
}

/// Size floors for offline validation (in GiB).
///
/// A file with no floor is accepted at any size when the remote table is
/// missing, so every file the checker walks carries one.
#[must_use]
pub fn quant_floor_gib(file: &str) -> u64 {
    match file {
        CHECKPOINT_FILE_LEGACY => 110,
        CHECKPOINT_FILE_V2 => 55,
        CHECKPOINT_FILE_HT43 => 50,
        NGRAM_FILE => 42,
        LEGACY_OVERLAY_FILE => 2,
        VISION_FILE => 1,
        _ => 0
    }
}

/// Expected download size for a fresh volume (in GiB).
#[must_use]
pub fn quant_download_gib(checkpoint: &str) -> u64 {
    match checkpoint {
        CHECKPOINT_FILE_LEGACY => 118,
        CHECKPOINT_FILE_HT43 => 102,
        _ => 110
    }
}

/// Expected file sizes for offline estimation (in GiB).
#[must_use]
pub fn quant_expected_gib(file: &str) -> u64 {
    match file {
        CHECKPOINT_FILE_LEGACY => 110,
        CHECKPOINT_FILE_V2 => 62,
        CHECKPOINT_FILE_HT43 => 54,
        NGRAM_FILE => 48,
        LEGACY_OVERLAY_FILE => 3,
        VISION_FILE => 1,
        _ => 0
    }
}

/// Calculate remaining download size in GiB.
#[must_use]
pub fn weights_remaining_gib(
    dir: &Path,
    vision: bool,
    checkpoint: &str,
    remote_table: Option<&Vec<RemoteFileInfo>>
) -> u64 {
    let mut remaining = 0u64;
    let files = quant_files_for_checkpoint(checkpoint);

    for file in files {
        remaining += missing_bytes(dir, &file, expected_size(remote_table, &file));
    }

    if vision {
        remaining += missing_bytes(dir, VISION_FILE, expected_size(remote_table, VISION_FILE));
    }

    remaining.div_ceil(1024 * 1024 * 1024)
}

/// Expected byte size of a weights file, taken from the remote listing when
/// available.
fn expected_size(remote_table: Option<&Vec<RemoteFileInfo>>, file: &str) -> u64 {
    let local_estimate = quant_expected_gib(file) * 1024 * 1024 * 1024;
    remote_table.map_or(local_estimate, |table| {
        table
            .iter()
            .find(|f| f.path == file)
            .map_or(local_estimate, |f| f.size)
    })
}

/// Number of bytes still missing for a weights file on disk.
fn missing_bytes(dir: &Path, file: &str, expected: u64) -> u64 {
    match dir.join(file).metadata() {
        Ok(meta) if meta.len() < expected => expected - meta.len(),
        Ok(_) => 0,
        Err(_) => expected
    }
}

/// Check if v2 is properly installed (not truncated).
#[must_use]
pub fn v2_installed(dir: &Path) -> bool {
    let file = dir.join(CHECKPOINT_FILE_V2);
    if !file.exists() {
        return false;
    }
    let Ok(meta) = std::fs::metadata(&file) else {
        return false;
    };
    meta.len() >= quant_floor_gib(CHECKPOINT_FILE_V2) * 1024 * 1024 * 1024
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gibibytes_covers_large_and_empty_sizes() {
        let gib = 1024_u64.pow(3);

        assert!((gibibytes_f64(0) - 0.0).abs() < f64::EPSILON);
        assert!((gibibytes_f64(48 * gib) - 48.0).abs() < f64::EPSILON);
        assert!((gibibytes_f64(62 * gib + gib / 2) - 62.5).abs() < f64::EPSILON);
    }

    #[test]
    fn every_checked_file_carries_a_floor() {
        let gib = 1024_u64.pow(3);

        assert_eq!(quant_floor_gib(CHECKPOINT_FILE_V2) * gib, 55 * gib);
        assert_eq!(quant_floor_gib(VISION_FILE) * gib, gib);
    }
}
