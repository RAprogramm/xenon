// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! How current a model folder is against the listing its catalog names, the
//! date the folder's own files carry, and the update date a repository
//! publishes.

use std::{
    fs::{metadata, read_dir, read_to_string},
    path::Path,
    time::{SystemTime, UNIX_EPOCH}
};

use super::{
    checkpoint::selected_checkpoint,
    hf_api::{HfApi, RemoteFileInfo, RemoteInfo}
};
use crate::{
    config::Config,
    registry::{
        models::ModelKey,
        upstream::{UpstreamFile, current}
    },
    time::short_date
};

/// How current the files in a folder are, when the listing answers.
///
/// The main model is measured against its own repository and the checkpoint
/// the configuration names. A catalog model is measured against the
/// repository the catalog lists for it: every file the listing publishes has
/// to sit in the folder at the size the listing gives.
///
/// # Arguments
///
/// * `config` — the configuration the flag and the checkpoint come from.
/// * `model` — the model the folder belongs to.
/// * `dir` — the folder that holds the weights.
///
/// # Returns
///
/// `Some("current")`, `Some("changed")`, or `None` when the listing stays
/// silent.
///
/// # Errors
///
/// Returns an error when the check cannot run.
pub fn freshness_for(
    config: &Config,
    model: ModelKey,
    dir: &Path
) -> crate::error::AppResult<Option<String>> {
    if model == ModelKey::Qwen {
        return super::checker::weights_fresh(
            dir,
            config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false),
            &selected_checkpoint(config)
        );
    }
    let catalog = current();
    let Some(entry) = catalog.model(model.upstream_key()) else {
        return Ok(None);
    };
    let api = HfApi::with_repo(&entry.hf_repo);
    let Ok(table) = api.fetch_tree() else {
        return Ok(None);
    };
    let changed = !sizes_agree(&entry.files, &table, dir);
    Ok(Some(
        if changed { "changed" } else { "current" }.to_string()
    ))
}

/// Whether an added model's folder and saved record match the eligible
/// files of an upstream listing.
///
/// Matches the exclusions of `refreshed_files` (dotfiles and empty files are
/// excluded). Unlike [`sizes_agree`], this requires the saved path set and
/// the eligible upstream path set to match — so additions, removals, and
/// renames (such as `old.hgn` → `new.hgn`) are detected — and requires every
/// eligible upstream file to sit on disk at its listed size.
///
/// # Arguments
///
/// * `expected` — the files recorded for the added model.
/// * `listing` — the recursive upstream listing for the repository.
/// * `dir` — the folder that holds the model's files.
#[must_use]
pub fn added_sizes_agree(
    expected: &[UpstreamFile],
    listing: &[RemoteFileInfo],
    dir: &Path
) -> bool {
    let eligible: Vec<&RemoteFileInfo> = listing
        .iter()
        .filter(|file| !file.path.starts_with('.') && file.size > 0)
        .collect();
    if eligible.len() != expected.len() {
        return false;
    }
    eligible.iter().all(|remote| {
        let recorded = expected.iter().any(|file| file.path == remote.path);
        let local = dir.join(&remote.path).metadata().map_or(0, |m| m.len());
        recorded && local == remote.size
    })
}

/// Whether every file a record names sits in the folder at the size that
/// governs it.
///
/// The listing gives the size for a file the upstream still lists, and the
/// record's own size for a file it dropped. A file the folder lost reads as
/// changed, because the size on disk is zero.
///
/// # Arguments
///
/// * `expected` — the files the folder must hold, as the record lists them.
/// * `listing` — the files the upstream lists for the folder.
/// * `dir` — the folder the files sit in.
#[must_use]
pub fn sizes_agree(expected: &[UpstreamFile], listing: &[RemoteFileInfo], dir: &Path) -> bool {
    expected.iter().all(|file| {
        let local = dir.join(&file.path).metadata().map_or(0, |m| m.len());
        listing
            .iter()
            .find(|remote| remote.path == file.path)
            .map_or(local == file.size, |remote| remote.size == local)
    })
}

/// The revision the machine holds for a model: the SHA of the commit the
/// files were fetched from, and the day the files landed on this machine.
#[derive(Debug, Clone)]
pub struct LocalRevision {
    /// The SHA the files were fetched from, empty when nothing records one.
    pub sha:        String,
    /// The day the files landed on this machine, as `2026-12-05`, `None`
    /// when the folder names no moment.
    pub fetched_on: Option<String>
}

impl LocalRevision {
    /// The revision recorded for a standalone model folder: the commit SHA
    /// from the folder's own Hugging Face download metadata
    /// (`.cache/huggingface/download/**/*.metadata`), and the day the folder
    /// last changed as the day the files landed.
    ///
    /// A folder downloaded without Hugging Face metadata (for example through
    /// `curl`) or with removed metadata records no SHA instead of borrowing
    /// the shared global `~/.cache/huggingface/hub` ref, which is not bound
    /// to this folder.
    ///
    /// # Arguments
    ///
    /// * `_repo` — retained for callers; revision evidence comes from `dir`.
    /// * `dir` — the folder that holds the model's files.
    ///
    /// # Returns
    ///
    /// The revision recorded inside the folder, with an empty SHA when none
    /// exists.
    #[must_use]
    pub fn for_repo(_repo: &str, dir: &Path) -> Self {
        Self {
            sha:        local_dir_sha(dir),
            fetched_on: folder_date(dir)
        }
    }
}

/// The newest commit SHA recorded by Hugging Face inside a standalone
/// `local_dir`: line 1 of `.cache/huggingface/download/**/*.metadata`.
///
/// Only well-formed 40-character ASCII hex commit hashes are accepted, and
/// when several metadata files exist the one with the newest modification
/// time wins. Returns an empty string when the folder carries no valid
/// metadata.
#[must_use]
pub fn local_dir_sha(dir: &Path) -> String {
    let download_dir = dir.join(".cache/huggingface/download");
    let mut best: Option<(SystemTime, String)> = None;
    newest_metadata_sha(&download_dir, &mut best);
    best.map_or_else(String::new, |(_, sha)| sha)
}

/// Walk a Hugging Face `download/` metadata tree and track the newest valid
/// 40-character commit hash.
fn newest_metadata_sha(dir: &Path, best: &mut Option<(SystemTime, String)>) {
    let Ok(entries) = read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let path = entry.path();
        if meta.is_dir() {
            newest_metadata_sha(&path, best);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("metadata") {
            continue;
        }
        let Ok(content) = read_to_string(&path) else {
            continue;
        };
        let Some(first_line) = content.lines().next() else {
            continue;
        };
        let sha = first_line.trim().to_ascii_lowercase();
        if !is_commit_sha(&sha) {
            continue;
        }
        let Ok(mtime) = meta.modified() else {
            continue;
        };
        if best
            .as_ref()
            .is_none_or(|(best_mtime, _)| mtime > *best_mtime)
        {
            *best = Some((mtime, sha));
        }
    }
}

/// Whether `sha` is a 40-character lower-case ASCII hex Git commit hash.
fn is_commit_sha(sha: &str) -> bool {
    sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The SHA the shared Hugging Face hub cache records for the `main` ref of a
/// repository.
///
/// This ref belongs to the centralized content-addressed hub cache
/// (`~/.cache/huggingface/hub/`), not to standalone `local_dir` folders. For
/// a standalone model folder, use [`local_dir_sha`] instead.
///
/// # Arguments
///
/// * `repo` — the repository on Hugging Face.
///
/// # Returns
///
/// The SHA in lower-case hex, empty when the cache holds no ref for the
/// repository.
#[must_use]
pub fn refs_main_sha(repo: &str) -> String {
    let Some(home) = dirs::home_dir() else {
        return String::new();
    };
    let path = home
        .join(".cache/huggingface/hub")
        .join(format!("models--{}", repo.replace('/', "--")))
        .join("refs/main");
    read_to_string(path).map_or_default(|sha| sha.trim().to_ascii_lowercase())
}

/// The date of one revision of a repository: the commit date the commits
/// endpoint states for the revision.
///
/// A revision the endpoint carries no date for, or a repository that stays
/// silent, answers no date, and the caller answers that silence instead of
/// inventing one.
///
/// # Arguments
///
/// * `repo` — the repository on Hugging Face.
/// * `sha` — the revision the date is read for.
///
/// # Returns
///
/// The date in short form, as `2026-11-26`, or `None` when no answer
/// arrives.
#[must_use]
pub fn revision_date_for(repo: &str, sha: &str) -> Option<String> {
    HfApi::with_repo(repo).fetch_commit_date(sha).ok()
}

/// What the upstream states for one model: the SHA of its newest revision
/// and the date that revision carries.
///
/// The catalog names the repository of the model; the endpoint answers. A
/// model the catalog does not name, or an endpoint that stays silent,
/// carries nothing, and the caller answers that silence instead of
/// inventing an answer.
///
/// # Arguments
///
/// * `model` — the model the facts are read for.
///
/// # Returns
///
/// The facts the endpoint states for the model's repository, with an empty
/// SHA and no date when nothing arrives.
#[must_use]
pub fn remote_info_for(model: ModelKey) -> RemoteInfo {
    let catalog = current();
    let Some(entry) = catalog.model(model.upstream_key()) else {
        return silent_info();
    };
    HfApi::with_repo(&entry.hf_repo)
        .fetch_info()
        .unwrap_or_else(|_| silent_info())
}

/// The answer of an endpoint that stays silent: no SHA and no date.
const fn silent_info() -> RemoteInfo {
    RemoteInfo {
        sha:           String::new(),
        last_modified: None
    }
}

/// The date the files of a folder carry: the newest modification time among
/// them, as the short date.
///
/// A folder states no version and no date of its own; the files it holds
/// state when they were written. The newest of those times is the day the
/// folder last changed — the day the model was fetched or updated. A folder
/// that holds no file answers the folder's own modification time; a folder
/// that cannot be read answers no date.
///
/// # Arguments
///
/// * `dir` — the folder whose files state the date.
///
/// # Returns
///
/// The date in short form, as `2026-12-29`, or `None` when the folder names
/// no moment.
#[must_use]
pub fn folder_date(dir: &Path) -> Option<String> {
    let mut newest: Option<SystemTime> = None;
    newest_mtime(dir, &mut newest);
    let newest = newest.or_else(|| metadata(dir).ok().and_then(|meta| meta.modified().ok()))?;
    let secs = newest.duration_since(UNIX_EPOCH).ok()?.as_secs();
    short_date(secs)
}

/// Track the newest modification time inside a directory tree.
fn newest_mtime(dir: &Path, newest: &mut Option<SystemTime>) {
    let Ok(entries) = read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            newest_mtime(&entry.path(), newest);
        } else if let Ok(mtime) = meta.modified()
            && newest.is_none_or(|current| mtime > current)
        {
            *newest = Some(mtime);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use super::*;

    /// One file the record of a model names.
    fn record(path: &str, size: u64) -> UpstreamFile {
        UpstreamFile {
            path: String::from(path),
            size,
            sha256: None
        }
    }

    /// One file the upstream lists for a model.
    fn file(path: &str, size: u64) -> RemoteFileInfo {
        RemoteFileInfo {
            path: String::from(path),
            sha256: String::new(),
            size
        }
    }

    /// A folder of its own holding one file of four bytes.
    fn folder() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.hgn"), b"1234").expect("the file");
        let path = dir.path().to_path_buf();
        (dir, path)
    }

    #[test]
    fn a_folder_holding_every_listed_file_at_its_size_agrees() {
        let (_dir, path) = folder();
        assert!(sizes_agree(
            &[record("model.hgn", 4)],
            &[file("model.hgn", 4)],
            &path
        ));
    }

    #[test]
    fn a_file_the_upstream_grew_reads_as_changed() {
        let (_dir, path) = folder();
        assert!(!sizes_agree(
            &[record("model.hgn", 4)],
            &[file("model.hgn", 9)],
            &path
        ));
    }

    #[test]
    fn a_file_the_folder_lost_reads_as_changed() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        assert!(!sizes_agree(
            &[record("model.hgn", 4)],
            &[file("model.hgn", 4)],
            dir.path()
        ));
    }

    #[test]
    fn a_folder_with_nothing_to_check_agrees() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        assert!(sizes_agree(&[], &[file("model.hgn", 4)], dir.path()));
    }

    #[test]
    fn added_sizes_agree_detects_additions_and_removals() {
        let (_dir, path) = folder();
        assert!(added_sizes_agree(
            &[record("model.hgn", 4)],
            &[
                file("model.hgn", 4),
                file(".gitattributes", 2),
                file("empty.hgn", 0)
            ],
            &path
        ));
        assert!(
            !added_sizes_agree(&[record("model.hgn", 4)], &[file("new.hgn", 4)], &path),
            "a renamed file must not agree"
        );
        assert!(
            !added_sizes_agree(
                &[record("model.hgn", 4)],
                &[file("model.hgn", 4), file("extra.json", 2)],
                &path
            ),
            "a newly added upstream file must not agree"
        );
        assert!(
            !added_sizes_agree(&[record("model.hgn", 4)], &[], &path),
            "a removed upstream file must not agree"
        );
    }

    #[test]
    fn local_dir_sha_reads_commit_hash_from_nested_metadata() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        let meta_dir = dir.path().join(".cache/huggingface/download/tokenizer");
        create_dir_all(&meta_dir).expect("the metadata folder");
        let sha = "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2";
        write(
            meta_dir.join("tokenizer.json.metadata"),
            format!("{sha}\netag123\n1712656091.123\n")
        )
        .expect("the metadata file");
        assert_eq!(local_dir_sha(dir.path()), sha);
    }

    #[test]
    fn local_dir_sha_ignores_invalid_and_missing_metadata() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        assert_eq!(local_dir_sha(dir.path()), "");
        let meta_dir = dir.path().join(".cache/huggingface/download");
        create_dir_all(&meta_dir).expect("the metadata folder");
        write(meta_dir.join("model.hgn.metadata"), "not-a-sha\n").expect("bad metadata");
        assert_eq!(local_dir_sha(dir.path()), "");
    }
}
