// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The folders inside the model folders that nothing reads.
//!
//! The NPU weights live in `models/halogen/npu`, not beside a checkpoint, and
//! the download keeps its Hugging Face cache outside the model folder. A model
//! folder that carries either holds gigabytes nothing reads — a folder an
//! older version left, or the cache of a model someone else published. The
//! sweep finds them by their place in the layout and hands them to the user
//! with their sizes, whoever published the model.

use std::{
    fs::{read_dir, remove_dir_all},
    path::{Path, PathBuf}
};

use crate::{
    cli::output::{ask_yes_no, can_ask, info, ok, warn},
    error::AppResult,
    registry::{npu::npu_dir, size::dir_size_recursive},
    size::gib_of
};

/// One folder inside a model folder that nothing reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleFolder {
    /// The folder on the disk.
    pub path: PathBuf,
    /// What the folder holds and why the machine reads nothing from it.
    pub kind: &'static str
}

/// What a folder of NPU models inside a model folder is.
const NPU_KIND: &str =
    "NPU models inside the model folder; Halogen Flash reads them from models/halogen/npu";

/// What a Hugging Face cache inside a model folder is.
const CACHE_KIND: &str = "the Hugging Face download cache inside the model folder; Xenon reads the model files beside it";

/// Find the folders the current layout reads nothing from.
///
/// # Arguments
///
/// * `base` — the folder that holds the model folders; its own `npu` entry is
///   the live NPU weights and is never flagged.
#[must_use]
pub fn find_stale_folders_at(base: &Path) -> Vec<StaleFolder> {
    let Ok(entries) = read_dir(base) else {
        return Vec::new();
    };
    let live_npu = base.join("npu");
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let model_dir = entry.path();
        if !model_dir.is_dir() || model_dir == live_npu {
            continue;
        }
        if model_dir.join("npu").is_dir() {
            found.push(StaleFolder {
                path: model_dir.join("npu"),
                kind: NPU_KIND
            });
        }
        if model_dir.join(".cache").is_dir() {
            found.push(StaleFolder {
                path: model_dir.join(".cache"),
                kind: CACHE_KIND
            });
        }
    }
    found
}

/// Find the stale folders of this machine.
///
/// A missing parent finds nothing: the sweep never scans a folder it
/// derived by guessing.
#[must_use]
pub fn find_stale_folders() -> Vec<StaleFolder> {
    npu_dir()
        .parent()
        .map_or_else(Vec::new, find_stale_folders_at)
}

/// Show the stale folders and delete them once the user agrees.
///
/// A run with no terminal does the same as `--yes`: the folders are named and
/// nothing is deleted, because no one is there to agree.
///
/// # Arguments
///
/// * `yes` — non-interactive: the folders are named, nothing is deleted.
///
/// # Errors
///
/// Returns an error when the question cannot be asked.
pub fn prompt_prune_stale_folders(yes: bool) -> AppResult<()> {
    let found = find_stale_folders();
    if found.is_empty() {
        return Ok(());
    }
    info("Folders the machine no longer reads:");
    let mut total = 0_u64;
    for folder in &found {
        let bytes = dir_size_recursive(&folder.path);
        total += bytes;
        info(&format!(
            "  {path} — {size} ({kind})",
            path = folder.path.display(),
            size = gib_of(bytes),
            kind = folder.kind
        ));
    }
    let delete = if yes || !can_ask() {
        warn(
            "The folders stay on disk. Run `xenon upgrade` in a terminal to answer the \
             question, or remove the folders by hand."
        );
        false
    } else {
        ask_yes_no("Delete these folders?", false)?
    };
    if delete {
        for folder in &found {
            match remove_dir_all(&folder.path) {
                Ok(()) => ok(&format!("Removed {}", folder.path.display())),
                Err(error) => warn(&format!(
                    "{} stayed on the disk: {error}",
                    folder.path.display()
                ))
            }
        }
        ok(&format!("Freed {}.", gib_of(total)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use super::*;

    #[test]
    fn a_model_folder_with_npu_and_cache_is_flagged_twice() {
        let root = tempfile::TempDir::new().unwrap();
        let model = root.path().join("qwen4-35b");
        create_dir_all(model.join("npu/decider-0.8b")).unwrap();
        create_dir_all(model.join(".cache/huggingface")).unwrap();
        write(model.join("npu/decider-0.8b/w.hgn"), b"weights").unwrap();
        let found = find_stale_folders_at(root.path());
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().any(|f| f.path == model.join("npu")));
        assert!(found.iter().any(|f| f.path == model.join(".cache")));
    }

    #[test]
    fn the_live_npu_folder_and_clean_models_are_not_flagged() {
        let root = tempfile::TempDir::new().unwrap();
        create_dir_all(root.path().join("npu/decider-0.8b")).unwrap();
        create_dir_all(root.path().join("inkling/tokenizer")).unwrap();
        assert_eq!(find_stale_folders_at(root.path()), Vec::new());
    }

    #[test]
    fn a_missing_base_finds_nothing() {
        assert_eq!(
            find_stale_folders_at(Path::new("/no/such/base")),
            [] as [StaleFolder; 0]
        );
    }
}
