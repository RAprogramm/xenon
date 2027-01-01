// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Size maths the weights layer works in: gibibytes, floors, estimates.

use std::path::Path;

use super::{
    constants::{
        CHECKPOINT_FILE_HT43, CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, LEGACY_OVERLAY_FILE,
        NGRAM_FILE, VISION_FILE
    },
    downloader::curl::staged_bytes,
    hf_api::RemoteFileInfo,
    quant::quant_files_for_checkpoint
};
pub use crate::size::gibibytes_f64;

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
        remaining += missing_bytes(
            dir,
            &file,
            expected_size(remote_table, &file),
            listed_sha(remote_table, &file)
        );
    }
    if vision {
        remaining += missing_bytes(
            dir,
            VISION_FILE,
            expected_size(remote_table, VISION_FILE),
            listed_sha(remote_table, VISION_FILE)
        );
    }
    remaining.div_ceil(1024 * 1024 * 1024)
}

/// Expected byte size of a weights file, taken from the remote listing when
/// available.
pub(super) fn expected_size(remote_table: Option<&Vec<RemoteFileInfo>>, file: &str) -> u64 {
    let local_estimate = quant_expected_gib(file) * 1024 * 1024 * 1024;
    remote_table.map_or(local_estimate, |table| {
        table
            .iter()
            .find(|f| f.path == file)
            .map_or(local_estimate, |f| f.size)
    })
}

/// The checksum the remote listing states for one file, when it states a
/// nonempty one.
fn listed_sha<'a>(remote_table: Option<&'a Vec<RemoteFileInfo>>, file: &str) -> Option<&'a str> {
    remote_table?
        .iter()
        .find(|f| f.path == file)
        .and_then(|f| (!f.sha256.is_empty()).then_some(f.sha256.as_str()))
}

/// Number of bytes the download still writes for one weights file.
///
/// The download lands in a downloader-owned temp, so a partial destination
/// is never consumed and never credited: the file is fetched from byte zero
/// and the whole `expected` is written. A temp the resume checks accept is
/// credited through [`staged_bytes`] — a complete temp credits the whole
/// file, a resumable temp credits its own bytes — and only when the listing
/// states the checksum the resume checks require.
pub(super) fn missing_bytes(dir: &Path, file: &str, expected: u64, sha256: Option<&str>) -> u64 {
    if let Some(staged) = staged_bytes(dir, file, expected, sha256) {
        return expected.saturating_sub(staged);
    }
    match dir.join(file).metadata() {
        Ok(meta) if meta.len() >= expected => 0,
        _ => expected
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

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

    /// A partial destination is never consumed by the staged fetch, so it is
    /// not credited: the file is fetched from byte zero. A full destination
    /// needs nothing, and an absent one needs the whole file.
    #[test]
    fn the_destination_logic_of_missing_bytes() {
        let dir = tempfile::tempdir().expect("a folder of its own");
        let file = dir.path().join("model.hgn");
        assert_eq!(
            missing_bytes(dir.path(), "model.hgn", 7, None),
            7,
            "an absent destination needs the whole file"
        );
        write(&file, b"123").expect("the file");
        assert_eq!(
            missing_bytes(dir.path(), "model.hgn", 7, None),
            7,
            "a partial destination is not credited"
        );
        write(&file, b"1234567").expect("the file");
        assert_eq!(
            missing_bytes(dir.path(), "model.hgn", 7, None),
            0,
            "a full destination needs nothing"
        );
    }

    /// A temp the resume checks accept is credited against the bytes the
    /// download still writes: a complete temp credits the whole file, a
    /// resumable temp credits its own bytes, and a checksum-free listing
    /// credits nothing.
    #[test]
    fn a_staged_temp_is_credited_against_the_remaining_bytes() {
        use crate::weights::downloader::curl::{meta_path, temp_for};
        let dir = tempfile::tempdir().expect("a folder of its own");
        let rel = "model.hgn";
        assert_eq!(
            missing_bytes(dir.path(), rel, 8, Some("sha")),
            8,
            "no temp and no destination"
        );
        let temp = temp_for(dir.path(), rel);
        create_dir_all(temp.parent().expect("the parent")).expect("the dir");
        write(&temp, b"12345678").expect("the temp");
        assert_eq!(
            missing_bytes(dir.path(), rel, 8, Some("sha")),
            0,
            "a complete temp credits the whole file"
        );
        write(&temp, b"123").expect("the temp");
        write(meta_path(&temp), r#"{"size":8,"sha256":"sha"}"#).expect("the meta");
        assert_eq!(
            missing_bytes(dir.path(), rel, 8, Some("sha")),
            5,
            "a resumable temp credits its own bytes"
        );
        assert_eq!(
            missing_bytes(dir.path(), rel, 8, None),
            8,
            "a checksum-free listing credits nothing"
        );
    }
}
