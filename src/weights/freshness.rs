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
    /// The revision the Hugging Face cache records for a repository: the
    /// SHA under `refs/main`, and the day the folder of the model last
    /// changed as the day the files landed.
    ///
    /// The cache keeps one ref file per branch of a repository, and the ref
    /// file names the revision the files were fetched from. A repository the
    /// cache holds no ref for records no SHA, and the caller answers that
    /// silence instead of inventing one.
    ///
    /// # Arguments
    ///
    /// * `repo` — the repository on Hugging Face.
    /// * `dir` — the folder that holds the model's files.
    ///
    /// # Returns
    ///
    /// The revision the cache states for the repository.
    #[must_use]
    pub fn for_repo(repo: &str, dir: &Path) -> Self {
        Self {
            sha:        refs_main_sha(repo),
            fetched_on: folder_date(dir)
        }
    }
}

/// The SHA the Hugging Face cache records for the `main` ref of a
/// repository.
///
/// The cache keeps the ref under `~/.cache/huggingface/hub/`, in a folder
/// named `models--{org}--{name}` with the organization and the name joined
/// by two dashes, and the `refs/main` file holds the SHA and nothing else.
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
    use std::fs::write;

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
}
