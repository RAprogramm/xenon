// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights checking — local floors first, then remote exact sizes.

use std::{collections::HashMap, path::Path};

use crate::{
    error::AppResult,
    weights::{
        RemoteFileInfo, TOKENIZER_REQUIRED, VISION_FILE, quant_files_for_checkpoint,
        quant_floor_gib
    }
};

/// Result of a single file check.
#[derive(Debug, Clone, PartialEq)]
pub enum FileStatus {
    /// Present and matches remote size exactly.
    Ok { file: String, size_gib: f64 },
    /// Present, size plausible, no remote listing.
    Unverified { file: String, size_gib: f64 },
    /// Not on disk.
    Missing { file: String },
    /// Present but wrong size (truncated/partial).
    Incomplete {
        file:         String,
        actual_gib:   f64,
        expected_gib: f64
    }
}

/// Weights check result.
#[derive(Debug, Clone)]
pub struct WeightsCheck {
    pub results:    Vec<FileStatus>,
    pub has_errors: bool
}

impl WeightsCheck {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            results:    Vec::new(),
            has_errors: false
        }
    }

    pub fn add(&mut self, status: FileStatus) {
        let is_error = matches!(
            status,
            FileStatus::Missing { .. } | FileStatus::Incomplete { .. }
        );
        if is_error {
            self.has_errors = true;
        }
        self.results.push(status);
    }

    #[must_use]
    pub const fn is_ok(&self) -> bool {
        !self.has_errors
    }

    /// Print the state of every model file.
    pub fn print_status(&self) {
        for status in &self.results {
            match status {
                FileStatus::Missing {
                    file
                } => {
                    crate::cli::output::warn(&format!("Missing model file: {file}"));
                }
                FileStatus::Incomplete {
                    file,
                    actual_gib,
                    expected_gib
                } => {
                    crate::cli::output::warn(&format!(
                        "Incomplete model file: {file} ({actual_gib:.1} GiB of {expected_gib:.1} GiB)"
                    ));
                }
                _ => {}
            }
        }
        for status in &self.results {
            match status {
                FileStatus::Ok {
                    file,
                    size_gib
                } => {
                    crate::cli::output::ok(&format!("Model file: {file} ({size_gib:.1} GiB)"));
                }
                FileStatus::Unverified {
                    file,
                    size_gib
                } => {
                    crate::cli::output::ok(&format!(
                        "Model file: {file} ({size_gib:.1} GiB, the size is not checked against the catalog)"
                    ));
                }
                _ => {}
            }
        }
    }
}

impl Default for WeightsCheck {
    fn default() -> Self {
        Self::new()
    }
}

/// Check the model files of one checkpoint.
///
/// A remote listing makes the check exact: every file has to carry the size
/// the catalog gives it. Without a listing a file is measured against the
/// floor its own name sets and is reported as unverified.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn weights_check(
    dir: &std::path::Path,
    vision: bool,
    checkpoint: &str,
    remote_table: Option<&Vec<RemoteFileInfo>>
) -> AppResult<WeightsCheck> {
    let mut check = WeightsCheck::new();
    let remote_map: HashMap<String, &RemoteFileInfo> =
        remote_table.map_or_default(|t| t.iter().map(|f| (f.path.clone(), f)).collect());

    let files = quant_files_for_checkpoint(checkpoint);
    for file in files {
        let path = dir.join(&file);
        check_file(&mut check, &file, &path, remote_map.get(&file).copied())?;
    }

    if vision {
        let path = dir.join(VISION_FILE);
        check_file(
            &mut check,
            VISION_FILE,
            &path,
            remote_map.get(VISION_FILE).copied()
        )?;
    }

    for file in TOKENIZER_REQUIRED {
        let path = dir.join(file);
        if !path.exists() || path.metadata().map_or(true, |m| m.len() == 0) {
            check.add(FileStatus::Missing {
                file: file.to_string()
            });
        }
    }

    Ok(check)
}

fn check_file(
    check: &mut WeightsCheck,
    file: &str,
    path: &Path,
    remote: Option<&RemoteFileInfo>
) -> AppResult<()> {
    if !path.exists() {
        check.add(FileStatus::Missing {
            file: file.to_string()
        });
        return Ok(());
    }

    let meta = path.metadata()?;
    let actual = meta.len();

    if actual == 0 {
        check.add(FileStatus::Incomplete {
            file:         file.to_string(),
            actual_gib:   0.0,
            expected_gib: remote.map_or(0.0, |file| crate::weights::gibibytes_f64(file.size))
        });
        return Ok(());
    }

    if let Some(remote) = remote {
        let expected = remote.size;
        if actual == expected {
            check.add(FileStatus::Ok {
                file:     file.to_string(),
                size_gib: crate::weights::gibibytes_f64(actual)
            });
        } else {
            check.add(FileStatus::Incomplete {
                file:         file.to_string(),
                actual_gib:   crate::weights::gibibytes_f64(actual),
                expected_gib: crate::weights::gibibytes_f64(expected)
            });
        }
    } else {
        let floor = quant_floor_gib(file) * 1024 * 1024 * 1024;
        if actual < floor {
            check.add(FileStatus::Incomplete {
                file:         file.to_string(),
                actual_gib:   crate::weights::gibibytes_f64(actual),
                expected_gib: crate::weights::gibibytes_f64(floor)
            });
        } else {
            check.add(FileStatus::Unverified {
                file:     file.to_string(),
                size_gib: crate::weights::gibibytes_f64(actual)
            });
        }
    }

    Ok(())
}

/// Check the files locally first, then against the catalog when local fails.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn weights_check_auto(dir: &Path, vision: bool, checkpoint: &str) -> AppResult<WeightsCheck> {
    let local_check = weights_check(dir, vision, checkpoint, None)?;

    if local_check.is_ok() {
        return Ok(local_check);
    }

    let api = crate::weights::hf_api::HfApi::new();
    api.fetch_tree().map_or(Ok(local_check), |remote_table| {
        weights_check(dir, vision, checkpoint, Some(&remote_table))
    })
}

/// Check if weights are "current" (match remote exactly).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn weights_fresh(dir: &Path, vision: bool, checkpoint: &str) -> AppResult<Option<String>> {
    let api = crate::weights::hf_api::HfApi::new();
    let remote_table = api.fetch_tree().ok();

    if let Some(table) = remote_table {
        let check = weights_check(dir, vision, checkpoint, Some(&table))?;
        if check.is_ok() {
            Ok(Some("current".to_string()))
        } else {
            Ok(Some("changed".to_string()))
        }
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::File, io::Write};

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn test_weights_check_missing() {
        let dir = TempDir::new().unwrap();
        let check = weights_check(dir.path(), false, "qwen38-flash-next-v2.hgn", None).unwrap();
        assert!(check.has_errors);
        assert!(
            check
                .results
                .iter()
                .any(|r| matches!(r, FileStatus::Missing { .. }))
        );
    }

    #[test]
    fn test_weights_check_present() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("qwen38-flash-next-v2.hgn");
        let mut f = File::create(&file).unwrap();
        f.write_all(&vec![0u8; 100 * 1024 * 1024]).unwrap();

        let check = weights_check(dir.path(), false, "qwen38-flash-next-v2.hgn", None).unwrap();
        assert!(check.has_errors);
    }

    #[test]
    fn the_catalog_listing_decides_how_exact_the_check_is() {
        let dir = TempDir::new().unwrap();
        File::create(dir.path().join("qwen38-flash-next-v2.hgn"))
            .unwrap()
            .set_len(56_u64 * 1024 * 1024 * 1024)
            .unwrap();

        let without_listing =
            weights_check(dir.path(), false, "qwen38-flash-next-v2.hgn", None).unwrap();
        assert!(
            without_listing
                .results
                .iter()
                .any(|r| matches!(r, FileStatus::Unverified { .. })),
            "a file above its floor passes on the floor alone"
        );

        let listing = vec![RemoteFileInfo {
            path:   "qwen38-flash-next-v2.hgn".to_string(),
            sha256: "abc".to_string(),
            size:   62_u64 * 1024 * 1024 * 1024
        }];
        let with_listing = weights_check(
            dir.path(),
            false,
            "qwen38-flash-next-v2.hgn",
            Some(&listing)
        )
        .unwrap();
        assert!(
            with_listing
                .results
                .iter()
                .any(|r| matches!(r, FileStatus::Incomplete { .. })),
            "the listing decides once it is there"
        );
    }

    #[test]
    fn test_weights_check_ok_with_remote() {
        let dir = TempDir::new().unwrap();
        let checkpoint_size = 62_u64 * 1024 * 1024 * 1024;
        let ngram_size = 48_u64 * 1024 * 1024 * 1024;

        let checkpoint = dir.path().join("qwen38-flash-next-v2.hgn");
        File::create(&checkpoint)
            .unwrap()
            .set_len(checkpoint_size)
            .unwrap();

        let ngram = dir.path().join("qwen38-flash-next-ngram.hgn");
        File::create(&ngram).unwrap().set_len(ngram_size).unwrap();

        let tokenizer = dir.path().join("tokenizer");
        std::fs::create_dir_all(&tokenizer).unwrap();
        std::fs::write(tokenizer.join("tokenizer.json"), b"{}").unwrap();
        std::fs::write(tokenizer.join("tokenizer_config.json"), b"{}").unwrap();

        let remote = vec![
            RemoteFileInfo {
                path:   "qwen38-flash-next-v2.hgn".to_string(),
                sha256: "abc".to_string(),
                size:   checkpoint_size
            },
            RemoteFileInfo {
                path:   "qwen38-flash-next-ngram.hgn".to_string(),
                sha256: "def".to_string(),
                size:   ngram_size
            },
        ];

        let check =
            weights_check(dir.path(), false, "qwen38-flash-next-v2.hgn", Some(&remote)).unwrap();
        assert!(check.is_ok());
        assert!(
            check
                .results
                .iter()
                .any(|r| matches!(r, FileStatus::Ok { .. }))
        );
    }

    #[test]
    fn test_file_status_printing() {
        let mut check = WeightsCheck::new();
        check.add(FileStatus::Missing {
            file: "test.hgn".to_string()
        });
        check.add(FileStatus::Ok {
            file:     "ok.hgn".to_string(),
            size_gib: 62.0
        });
        check.add(FileStatus::Unverified {
            file:     "unverified.hgn".to_string(),
            size_gib: 50.0
        });
        check.add(FileStatus::Incomplete {
            file:         "bad.hgn".to_string(),
            actual_gib:   10.0,
            expected_gib: 62.0
        });

        check.print_status();
    }
}
