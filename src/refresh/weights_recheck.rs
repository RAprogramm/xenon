// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Weights re-check after refresh.

use std::{
    fs::{read_dir, remove_file},
    path::Path
};

use crate::{
    config::Config,
    error::{AppError, AppResult},
    registry::{
        LocalModel, ModelState,
        local::{checkpoint_of, load, save},
        model_dir, model_state,
        models::{MODEL_KEYS, ModelKey},
        upstream::{UpstreamFile, UpstreamModel, current}
    },
    weights::{
        added_sizes_agree,
        downloader::{download_repo, download_weights},
        freshness_for,
        hf_api::{HfApi, RemoteFileInfo},
        loom_package_dir,
        progress::reporter,
        report_download, selected_checkpoint, weights_check_auto, weights_fresh
    }
};

/// Re-check weights after refresh.
///
/// A Loom program package refuses the recheck: the server runs the program
/// from the folder as-is and downloads, converts, and measures nothing for
/// it, so there are no model files to check or download.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `yes` — apply without the questions; the missing files download on their
///   own.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn recheck_weights(config: &Config, yes: bool) -> AppResult<()> {
    use crate::cli::output::{ask_yes_no, info, warn};
    if let Some(package) = loom_package_dir(config) {
        info(&format!(
            "The configured model is the Loom package {}. Halogen Flash serves the package as-is — there are no model files to check or download for it.",
            package.display()
        ));
        return Ok(());
    }
    let models_dir = config.configured_models_dir()?;
    let vision = config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let checkpoint = selected_checkpoint(config);
    info("Checking the model files again...");
    let changed = matches!(
        weights_fresh(&models_dir, vision, &checkpoint),
        Ok(Some(fresh)) if fresh.as_str() == "changed"
    );
    if changed {
        warn("The catalog lists other model files now. Download them again.");
    }
    let check = weights_check_auto(&models_dir, vision, &checkpoint)?;
    if check.has_errors {
        warn("Some model files are missing or too short:");
        check.print_status();
        if yes || ask_yes_no("Download the missing model files now?", true)? {
            let image = config.halogen_image.as_deref();
            let progress = Some(reporter(&checkpoint));
            report_download(
                "model files",
                download_weights(&models_dir, image, vision, &checkpoint, progress).await?
            )?;
        }
    }
    Ok(())
}

/// Re-check the installed catalog models and the added models against their
/// upstream listing.
///
/// The main model is answered by [`recheck_weights`]; every other model that
/// sits on disk is measured here: a partial install finishes, and a folder
/// the upstream lists other files for is fetched again. An added model is
/// measured against the repository it came from and the files its own record
/// names, so the recheck covers the models beyond the stock catalog too.
/// Nothing downloads when the disk and the listing agree: a folder the
/// machine does not hold stays out, and a folder that sits on this machine
/// without holding its record whole downloads again, even when the listing
/// says nothing new. When an added model downloads, the record is recomputed
/// from the refreshed listing the way the add derives it: the files become
/// the ones the listing states, the checkpoint becomes the largest plain
/// `.hgn` among them, and the files the listing no longer names leave the
/// folder once the download succeeds, so a failed download keeps the folder
/// intact and the saved record always names a checkpoint its own files hold.
/// Before the prune runs, the folder is verified to hold the files the
/// listing names, so a download that landed a different revision leaves the
/// folder intact instead of being pruned away. The record is saved only once
/// the download has succeeded, so the folder and the saved record stay in
/// agreement.
///
/// # Errors
///
/// Returns an error when the download fails, the refreshed listing carries no
/// checkpoint to re-derive, or the refreshed record cannot be saved.
pub async fn recheck_installed_models(config: &Config, yes: bool) -> AppResult<()> {
    use crate::cli::output::{ask_yes_no, info, warn};
    let mut stale = Vec::new();
    for key in MODEL_KEYS {
        if *key == ModelKey::Qwen {
            continue;
        }
        let disk_state = model_state(*key, config);
        if !disk_state.on_disk() {
            continue;
        }
        let changed = freshness_for(config, *key, model_dir(*key, config).as_path())?.as_deref()
            == Some("changed");
        if changed || disk_state == ModelState::Partial {
            stale.push(*key);
        }
    }
    let added = added_models_needing_download(config);
    if stale.is_empty() && added.is_empty() {
        return Ok(());
    }
    let named: Vec<String> = stale
        .iter()
        .map(|key| key.as_str().to_string())
        .chain(
            added
                .iter()
                .map(|(entry, _, _)| entry.model.hf_repo.clone())
        )
        .collect();
    warn(&format!(
        "The upstream lists other files for: {}",
        named.join(", ")
    ));
    if !yes && !ask_yes_no("Download the changed model files now?", true)? {
        info("Xenon skips the download. Run `xenon upgrade --models` to fetch them later.");
        return Ok(());
    }
    for key in stale {
        download_catalog_model(config, key).await?;
    }
    for (mut entry, files, listing) in added {
        entry.model.files = files;
        let Some(checkpoint) = checkpoint_of(&entry.model.files) else {
            return Err(AppError::Generic {
                message: format!(
                    "Xenon refuses to refresh {}: the refreshed listing carries no checkpoint file. The record keeps the checkpoint it was added with.",
                    entry.model.key
                )
            });
        };
        entry.model.checkpoint = Some(checkpoint);
        let dir = entry.dir(config);
        download_model(config, &entry.model, &dir).await?;
        if !entry.model.files_complete(&dir) {
            return Err(AppError::Generic {
                message: format!(
                    "Xenon refuses to refresh {}: the folder does not hold the files the refreshed listing names, so the download landed a different revision. The folder keeps what it holds and the record is unchanged.",
                    entry.model.key
                )
            });
        }
        prune_unlisted_files(&dir, &listing)?;
        save_refreshed(&entry)?;
    }
    Ok(())
}

/// Remove from the folder every file the upstream listing no longer names.
///
/// The keep-list is the full listing, not the refreshed record: a dotfile or
/// an empty file the upstream still publishes stays in the folder even though
/// the record leaves it out, because record eligibility and deletion
/// eligibility are separate questions. A file the upstream dropped or renamed
/// leaves the folder instead of lingering behind the record. Directories that
/// become empty stay; they hold nothing the listing names. Symlinks are left
/// alone and never followed, so a link out of the folder cannot drag the
/// files it points at into the prune, and the downloader-owned `.cache`
/// metadata survives, so the recorded revision stays readable.
///
/// # Arguments
///
/// * `dir` — the folder the files sit in.
/// * `listing` — the full upstream listing for the repository, the prune
///   keep-list.
///
/// # Errors
///
/// Returns an error when the folder cannot be read or a stale file removed.
fn prune_unlisted_files(dir: &Path, listing: &[RemoteFileInfo]) -> AppResult<()> {
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in read_dir(&folder)? {
            let entry = entry?;
            let path = entry.path();
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                folders.push(path);
                continue;
            }
            let relative = path.strip_prefix(dir).unwrap_or(path.as_path());
            let listed = listing.iter().any(|file| Path::new(&file.path) == relative);
            if !listed && !relative.starts_with(".cache") {
                remove_file(&path)?;
            }
        }
    }
    Ok(())
}

/// Write the refreshed record of one added model into the catalog file,
/// replacing the record the file holds for the same repository.
///
/// The repository is the identity the add path deduplicates by, so two adds
/// that share a key but differ in repository never overwrite each other.
///
/// # Errors
///
/// Returns an error when the catalog cannot be read or written.
fn save_refreshed(entry: &LocalModel) -> AppResult<()> {
    let mut models = load()?;
    if let Some(slot) = models
        .iter()
        .position(|held| held.model.hf_repo == entry.model.hf_repo)
    {
        models[slot] = entry.clone();
        save(&models)?;
    }
    Ok(())
}

/// The added models whose folder the machine downloads again, each with the
/// files the refreshed listing states for its record and the full listing the
/// prune keeps.
///
/// The listing is read the recursive tolerant way: every file entry counts at
/// any depth, an ordinary one whose checksum the listing hides or masks alike,
/// so a recorded file the upstream republishes at another size is measured and
/// the folder downloads again. Nested files (such as
/// `tokenizer/tokenizer.json`) stay in the result, so the refresh never treats
/// subfolder files as unlisted. A folder the machine does not hold is left out
/// before the listing is fetched at all, so an uninstalled model costs no
/// request.
///
/// A catalog that cannot be read is named in a warning and answers no added
/// model: the stock models still re-check. A repository the listing stays
/// silent for measures nothing and reads as unchanged, as a catalog model
/// the catalog lists no files for does.
///
/// # Arguments
///
/// * `config` — the configuration the model folders come from.
fn added_models_needing_download(
    config: &Config
) -> Vec<(LocalModel, Vec<UpstreamFile>, Vec<RemoteFileInfo>)> {
    use crate::cli::output::warn;
    let added = match load() {
        Ok(models) => models,
        Err(error) => {
            warn(&format!(
                "Xenon could not read the added-model catalog: {error}. The added models are not re-checked."
            ));
            return Vec::new();
        }
    };
    added
        .into_iter()
        .filter_map(|entry| {
            if !entry.dir(config).exists() {
                return None;
            }
            let listing = HfApi::with_repo(&entry.model.hf_repo)
                .fetch_tree_recursive_tolerant()
                .ok()?;
            if !folder_needs_download(&entry, config, &listing) {
                return None;
            }
            Some((entry, refreshed_files(&listing), listing))
        })
        .collect()
}

/// Whether the folder of an added model downloads its files again.
///
/// A folder the upstream lists other files for downloads them again, and so
/// does a folder that sits on this machine without holding its record whole:
/// an install that never finished completes even when the listing says
/// nothing new. The listing comparison weighs the eligible path sets and the
/// sizes, so an addition, removal, or rename is caught, and the record
/// comparison catches a folder that drifted from a record a failed refresh
/// left behind. A folder the machine does not hold stays out.
fn folder_needs_download(entry: &LocalModel, config: &Config, listing: &[RemoteFileInfo]) -> bool {
    let dir = entry.dir(config);
    dir.exists()
        && (!entry.model.files_complete(&dir)
            || !added_sizes_agree(&entry.model.files, listing, &dir))
}

/// The files of an added model as the refreshed listing states them, built
/// the way the record was built when the model was added: dotfiles and empty
/// files stay out, and a checksum the listing hides stays absent.
fn refreshed_files(listing: &[RemoteFileInfo]) -> Vec<UpstreamFile> {
    listing
        .iter()
        .filter(|file| !file.path.starts_with('.') && file.size > 0)
        .map(|file| UpstreamFile {
            path:   file.path.clone(),
            size:   file.size,
            sha256: Some(file.sha256.clone()).filter(|sha| !sha.is_empty())
        })
        .collect()
}

/// Fetch the files of one catalog model again.
///
/// # Errors
///
/// Returns an error when the catalog holds no entry for the model or the
/// download fails.
async fn download_catalog_model(config: &Config, key: ModelKey) -> AppResult<()> {
    let entry = current()
        .model(key.upstream_key())
        .cloned()
        .ok_or_else(|| AppError::Generic {
            message: format!(
                "Xenon can't download {key}: the catalog has no entry for it. Run xenon update and try again."
            )
        })?;
    let dir = model_dir(key, config);
    download_model(config, &entry, &dir).await
}

/// Fetch the files of one model again into the folder its record names.
///
/// # Arguments
///
/// * `config` — the configuration the engine image comes from.
/// * `entry` — the record of the model: its repository, checkpoint, and files.
/// * `dir` — the folder the files land in.
///
/// # Errors
///
/// Returns an error when the download fails.
async fn download_model(config: &Config, entry: &UpstreamModel, dir: &Path) -> AppResult<()> {
    use crate::cli::output::info;
    info(&format!("Downloading the {} model files...", entry.key));
    let progress = Some(reporter(entry.checkpoint.as_deref().unwrap_or(&entry.key)));
    report_download(
        "model files",
        download_repo(
            dir,
            &entry.hf_repo,
            &entry.files,
            config.halogen_image.as_deref(),
            progress
        )
        .await?
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{create_dir_all, write},
        os::unix::fs::symlink
    };

    use xenon_models::catalog::Task;

    use super::{
        checkpoint_of, folder_needs_download, prune_unlisted_files, recheck_weights,
        refreshed_files
    };
    use crate::{
        config::Config,
        registry::{
            LocalModel,
            upstream::{UpstreamFile, UpstreamModel}
        },
        weights::hf_api::{RemoteFileInfo, tree_files_tolerant}
    };

    /// One file the upstream listing states.
    fn listed(path: &str, sha256: &str, size: u64) -> RemoteFileInfo {
        RemoteFileInfo {
            path: path.to_string(),
            sha256: sha256.to_string(),
            size
        }
    }

    #[test]
    fn the_refreshed_files_carry_what_the_listing_states() {
        let sha = "a".repeat(64);
        let files = refreshed_files(&[
            listed("model.hgn", &sha, 4),
            listed(".gitattributes", "", 2),
            listed("empty.hgn", "", 0),
            listed("notes.md", "", 3)
        ]);
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["model.hgn", "notes.md"]);
        assert_eq!(files[0].sha256.as_deref(), Some(sha.as_str()));
        assert_eq!(files[1].sha256, None);
    }

    /// A Loom program package folder holding the manifest.
    fn package_dir() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.json"), "{}").expect("the manifest");
        dir
    }

    #[tokio::test]
    async fn a_package_checkpoint_refuses_the_recheck() {
        let dir = package_dir();
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        recheck_weights(&config, true)
            .await
            .expect("the package serves as-is; nothing to recheck");
    }

    #[tokio::test]
    async fn a_regular_checkpoint_runs_the_recheck_and_needs_the_models_dir() {
        let config = Config {
            halogen_checkpoint: Some("qwen38-flash-next-v2.hgn".to_string()),
            ..Config::default()
        };
        let error = recheck_weights(&config, true)
            .await
            .expect_err("the recheck runs and needs the models directory");
        assert!(error.to_string().contains("MODELS_DIR"), "{error}");
    }

    /// A configuration whose models root is the `halogen` folder of a
    /// temporary directory.
    fn rooted_config() -> (tempfile::TempDir, Config) {
        let root = tempfile::TempDir::new().expect("a folder of its own");
        let config = Config {
            models_dir: Some(root.path().join("halogen/main.hgn")),
            ..Config::default()
        };
        (root, config)
    }

    /// An added model whose record names one file of four bytes.
    fn added_model() -> LocalModel {
        LocalModel {
            task:  Task::Chat,
            model: UpstreamModel {
                key:         "swift".to_string(),
                label:       "Swift".to_string(),
                hf_repo:     "author/Swift".to_string(),
                image_tag:   None,
                checkpoint:  None,
                context:     None,
                serve_model: None,
                files:       vec![UpstreamFile {
                    path:   String::from("model.hgn"),
                    size:   4,
                    sha256: None
                }]
            }
        }
    }

    #[test]
    fn an_incomplete_folder_downloads_again_while_an_absent_one_stays_out() {
        let (_root, config) = rooted_config();
        let entry = added_model();
        let dir = entry.dir(&config);
        let listing = [listed("model.hgn", "", 4)];
        assert!(
            !folder_needs_download(&entry, &config, &listing),
            "a folder the machine does not hold stays out"
        );
        create_dir_all(&dir).expect("the folder");
        write(dir.join("model.hgn"), b"1").expect("the short file");
        assert!(
            folder_needs_download(&entry, &config, &listing),
            "an install that never finished downloads again, the listing unchanged"
        );
        write(dir.join("model.hgn"), b"1234").expect("the whole file");
        assert!(
            !folder_needs_download(&entry, &config, &listing),
            "a folder whole against the record and the listing stays out"
        );
    }

    /// The refreshed record re-derives its checkpoint from the refreshed
    /// listing the way the add derives it: the largest plain `.hgn` wins.
    #[test]
    fn a_refreshed_listing_re_derives_the_checkpoint() {
        let files = refreshed_files(&[
            listed("old-checkpoint.hgn", "", 10),
            listed("new-checkpoint.hgn", "", 20),
            listed("old-checkpoint-ngram.hgn", "", 100)
        ]);
        assert_eq!(
            checkpoint_of(&files).as_deref(),
            Some("new-checkpoint.hgn"),
            "the largest plain .hgn names the checkpoint; the sidecar stays out"
        );
    }

    /// A refreshed listing that carries no plain `.hgn` names no checkpoint,
    /// so the refresh refuses to save a record whose checkpoint is not among
    /// its own files.
    #[test]
    fn a_listing_without_a_checkpoint_refuses_the_refresh() {
        let files =
            refreshed_files(&[listed("notes.md", "", 3), listed("model-ngram.hgn", "", 9)]);
        assert_eq!(
            checkpoint_of(&files),
            None,
            "no plain .hgn means no checkpoint the record could name"
        );
    }

    /// The folder loses the files the refreshed listing no longer names, and
    /// keeps the ones it states.
    #[test]
    fn the_folder_loses_the_files_the_listing_no_longer_names() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("keep.hgn"), b"1").expect("the kept file");
        write(dir.path().join("drop.hgn"), b"1").expect("the dropped file");
        create_dir_all(dir.path().join("sub")).expect("the subfolder");
        write(dir.path().join("sub/keep.json"), b"1").expect("the kept nested file");
        write(dir.path().join("sub/drop.json"), b"1").expect("the dropped nested file");
        let listing = [listed("keep.hgn", "", 1), listed("sub/keep.json", "", 1)];
        prune_unlisted_files(dir.path(), &listing).expect("the prune");
        assert!(dir.path().join("keep.hgn").exists());
        assert!(dir.path().join("sub/keep.json").exists());
        assert!(!dir.path().join("drop.hgn").exists());
        assert!(!dir.path().join("sub/drop.json").exists());
    }

    /// A symlink out of the folder is left alone and never followed, so the
    /// files it points at stay untouched by the prune.
    #[cfg(unix)]
    #[test]
    fn the_prune_leaves_a_symlink_alone_and_never_follows_it() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        let outside = tempfile::TempDir::new().expect("a folder outside the model");
        write(outside.path().join("precious.hgn"), b"1").expect("the outside file");
        symlink(outside.path(), dir.path().join("link")).expect("the symlink");
        write(dir.path().join("drop.hgn"), b"1").expect("the dropped file");
        prune_unlisted_files(dir.path(), &[]).expect("the prune");
        assert!(
            outside.path().join("precious.hgn").exists(),
            "the symlink target survives the prune"
        );
        assert!(
            dir.path().join("link").symlink_metadata().is_ok(),
            "the symlink itself stays"
        );
        assert!(
            !dir.path().join("drop.hgn").exists(),
            "the unlisted file leaves"
        );
    }

    /// The downloader-owned `.cache` metadata survives the prune, so the
    /// revision the download recorded stays readable.
    #[test]
    fn the_prune_keeps_the_downloader_cache_metadata() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        let cache = dir.path().join(".cache/huggingface/download/model.hgn");
        create_dir_all(cache.parent().expect("the metadata folder")).expect("the cache folder");
        write(&cache, b"metadata").expect("the metadata");
        write(dir.path().join("drop.hgn"), b"1").expect("the dropped file");
        prune_unlisted_files(dir.path(), &[]).expect("the prune");
        assert!(cache.exists(), "the downloader metadata survives");
        assert!(
            !dir.path().join("drop.hgn").exists(),
            "the unlisted file leaves"
        );
    }

    /// The prune keeps the dotfiles and empty files the listing still
    /// publishes: the keep-list is the full listing, and the record's
    /// eligibility filter stays out of the deletion decision.
    #[test]
    fn the_prune_keeps_the_dotfiles_and_empty_files_the_listing_publishes() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.hgn"), b"1").expect("the model file");
        write(dir.path().join(".gitattributes"), b"1").expect("the dotfile");
        write(dir.path().join("empty.txt"), b"").expect("the empty file");
        let listing = [
            listed("model.hgn", "", 1),
            listed(".gitattributes", "", 1),
            listed("empty.txt", "", 0)
        ];
        prune_unlisted_files(dir.path(), &listing).expect("the prune");
        assert!(
            dir.path().join("model.hgn").exists(),
            "the model file stays"
        );
        assert!(
            dir.path().join(".gitattributes").exists(),
            "the published dotfile survives the prune"
        );
        assert!(
            dir.path().join("empty.txt").exists(),
            "the published empty file survives the prune"
        );
    }

    /// A folder whose file the upstream republished at another size downloads
    /// again: the stale record catches the drift the listing comparison alone
    /// misses, so a refresh that failed to save cannot strand the folder.
    #[test]
    fn a_record_stale_against_a_republished_size_downloads_again() {
        let (_root, config) = rooted_config();
        let entry = added_model();
        let dir = entry.dir(&config);
        create_dir_all(&dir).expect("the folder");
        write(dir.join("model.hgn"), b"12345").expect("the republished file");
        let listing = [listed("model.hgn", "", 5)];
        assert!(
            folder_needs_download(&entry, &config, &listing),
            "the record's own size catches a republished file"
        );
    }

    /// A tree answer whose checksums the repository hides: one masked LFS
    /// oid, one ordinary file with no LFS entry at all, and a directory.
    fn hidden_checksum_listing() -> serde_json::Value {
        serde_json::json!([
            {"type": "directory", "path": "tokenizer", "size": 0},
            {"type": "file", "path": "model.hgn", "size": 4,
             "lfs": {"oid": "****************************************************************", "size": 4}},
            {"type": "file", "path": "tokenizer.json", "size": 3}
        ])
    }

    #[test]
    fn a_hidden_checksum_still_carries_the_size_into_the_check() {
        let (_root, config) = rooted_config();
        let entry = added_model();
        let dir = entry.dir(&config);
        create_dir_all(&dir).expect("the folder");
        write(dir.join("model.hgn"), b"1").expect("the short file");
        let listing = tree_files_tolerant(&hidden_checksum_listing());
        let paths: Vec<&str> = listing.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["model.hgn", "tokenizer.json"]);
        assert_eq!(listing[0].size, 4);
        assert_eq!(listing[0].sha256, "");
        assert_eq!(listing[1].size, 3);
        assert!(
            folder_needs_download(&entry, &config, &listing),
            "a masked checksum still measures the recorded file"
        );
    }
}
