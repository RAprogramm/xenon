// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The folders Xenon keeps its own files in, and the atomic write they share.

use std::{
    fs::{read_dir, remove_dir_all, remove_file, rename, set_permissions},
    path::{Path, PathBuf}
};

use crate::{error::AppResult, registry::size::dir_size_recursive};

/// The folder Xenon's caches live in.
#[must_use]
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".cache")))
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("xenon")
}

/// The prompt-cache directory the server persists conversations into.
///
/// The configuration's `HALOGEN_CACHE_DIR` or the preset's `cache_dir`
/// overrides this. When neither is set, the server uses the default cache
/// directory under the user's cache folder.
#[must_use]
pub fn prompt_cache_dir(config: &crate::config::Config) -> PathBuf {
    config
        .halogen_cache_dir
        .as_deref()
        .filter(|dir| !dir.trim().is_empty())
        .map_or_else(cache_dir, PathBuf::from)
}

/// The bytes everything under `dir` holds.
///
/// # Arguments
///
/// * `dir` — the folder to measure.
///
/// # Returns
///
/// The apparent size of every file under `dir`, or `0` when the folder does
/// not exist.
#[must_use]
pub fn folder_bytes(dir: &Path) -> u64 {
    dir_size_recursive(dir)
}

/// What a prune deleted, and what the cache folder holds once it stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pruned {
    /// The bytes the prune deleted from the prompt cache.
    pub freed_bytes:     u64,
    /// The bytes the whole cache folder holds after the prune.
    pub remaining_bytes: u64,
    /// Whether the prune brought the cache folder under the budget.
    pub under_budget:    bool,
    /// The prompt-cache subtrees the prune deleted, oldest first.
    pub removed:         Vec<PathBuf>
}

/// Delete the oldest prompt-cache subtrees until the whole cache folder sits
/// under the budget, oldest first, stopping when nothing older remains.
///
/// The prompt cache keeps one subtree per configuration: the engine build,
/// the weights file, the context size, and every setting that changes the
/// saved bytes. The deletion set stops at the prompt-cache folder: the
/// knowledge base and the upstream registry cache sit beside it under the
/// same cache folder, and they are not the prompt cache's to remove. When
/// the prompt-cache folder is the whole cache folder, the prune deletes
/// nothing, so those files survive the setting that points the prompt cache
/// at the cache folder itself.
///
/// # Arguments
///
/// * `cache` — the whole cache folder the budget weighs.
/// * `prompt` — the prompt-cache folder whose subtrees the prune deletes.
/// * `budget_bytes` — the budget the prune works toward.
///
/// # Errors
///
/// Returns an error when a subtree cannot be removed. A folder the prune
/// cannot list is left alone, and the prune deletes nothing from it.
pub fn prune_to_budget(cache: &Path, prompt: &Path, budget_bytes: u64) -> AppResult<Pruned> {
    let total = folder_bytes(cache);
    let pruned = Pruned {
        freed_bytes:     0,
        remaining_bytes: total,
        under_budget:    total <= budget_bytes,
        removed:         Vec::new()
    };
    if total <= budget_bytes || prompt == cache {
        return Ok(pruned);
    }
    let mut freed = 0u64;
    let mut removed = Vec::new();
    for path in oldest_first(prompt) {
        if total.saturating_sub(freed) <= budget_bytes {
            break;
        }
        let size = dir_size_recursive(&path);
        remove_dir_all(&path)?;
        freed += size;
        removed.push(path);
    }
    let remaining_bytes = folder_bytes(cache);
    Ok(Pruned {
        freed_bytes: freed,
        remaining_bytes,
        under_budget: remaining_bytes <= budget_bytes,
        removed
    })
}

/// The directories under `prompt`, oldest first by their last write.
fn oldest_first(prompt: &Path) -> Vec<PathBuf> {
    let mut subtrees: Vec<(std::time::SystemTime, PathBuf)> = read_dir(prompt)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            if !metadata.is_dir() {
                return None;
            }
            let written = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
            Some((written, entry.path()))
        })
        .collect();
    subtrees.sort_by_key(|(written, _)| *written);
    subtrees.into_iter().map(|(_, path)| path).collect()
}

/// Write `content` to `path` atomically: through a uniquely named temporary
/// file beside it, synced, and renamed into place, so a reader never sees
/// half of it and two writers never share a temporary.
///
/// # Arguments
///
/// * `path` — the file to write.
/// * `content` — what the file holds.
///
/// # Errors
///
/// Returns an error when the temporary file cannot be written, synced, or
/// renamed. The temporary file is removed when the write fails.
pub fn write_atomic(path: &Path, content: &str) -> AppResult<()> {
    write_temporary(path, content, None)
}

/// [`write_atomic`] for a file only its owner may read: on Unix the result
/// carries mode 0600.
///
/// # Errors
///
/// Same as [`write_atomic`].
pub fn write_private_atomic(path: &Path, content: &str) -> AppResult<()> {
    write_temporary(path, content, Some(0o600))
}

/// Write the temporary, apply the mode, and rename it over `path`; remove
/// the temporary when any step fails.
fn write_temporary(path: &Path, content: &str, mode: Option<u32>) -> AppResult<()> {
    let temporary = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4().simple()));
    let result = (|| -> AppResult<()> {
        use std::io::Write as _;
        let mut file = open_temporary(&temporary, mode)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        apply_mode(&temporary, mode)?;
        rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = remove_file(&temporary);
    }
    result
}

/// Create the temporary file carrying the caller's mode from the first byte,
/// so a private file is never world-readable, even for a moment.
#[cfg(unix)]
fn open_temporary(temporary: &Path, mode: Option<u32>) -> AppResult<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true).truncate(true);
    if let Some(mode) = mode {
        options.mode(mode);
    }
    Ok(options.open(temporary)?)
}

/// The mode does not exist at creation off Unix; the write keeps the defaults.
#[cfg(not(unix))]
fn open_temporary(temporary: &Path, _mode: Option<u32>) -> AppResult<std::fs::File> {
    std::fs::File::create(temporary).map_err(Into::into)
}

/// Give the temporary file the mode the caller asked for.
#[cfg(unix)]
fn apply_mode(temporary: &Path, mode: Option<u32>) -> AppResult<()> {
    use std::os::unix::fs::PermissionsExt as _;
    if let Some(mode) = mode {
        set_permissions(temporary, std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// The mode does not exist off Unix; the write keeps the default permissions.
#[cfg(not(unix))]
fn apply_mode(_temporary: &Path, _mode: Option<u32>) -> AppResult<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::{metadata, read_dir};

    use super::*;

    #[test]
    fn the_cache_folder_ends_with_xenon() {
        assert!(cache_dir().ends_with("xenon"));
    }

    #[cfg(unix)]
    #[test]
    fn the_private_write_carries_owner_only_permissions() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("state.env");
        write_private_atomic(&path, "LAST_MODEL=qwen3.8\n").expect("private write");
        let mode = metadata(&path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    /// The bytes in one mebibyte.
    const MIB: u64 = 1024 * 1024;

    /// The seconds in one day.
    const DAY: u64 = 24 * 60 * 60;

    /// A fixture tree inside one temporary folder: the cache folder holds
    /// the prompt cache, the knowledge base, and the upstream registry cache
    /// the prune must not touch.
    struct Fixture {
        root:      tempfile::TempDir,
        cache:     PathBuf,
        prompt:    PathBuf,
        knowledge: PathBuf
    }

    impl Fixture {
        /// Build the tree and fill it: the prompt cache holds three subtrees
        /// of eight mebibytes each, aged one, ten, and thirty days, and the
        /// knowledge base beside them holds eight mebibytes.
        fn full() -> Self {
            let root = tempfile::Builder::new()
                .prefix("xenon-cache-")
                .tempdir()
                .expect("the fixture folder");
            let cache = root.path().join("xenon");
            let prompt = cache.join("prompt-cache");
            let knowledge = cache.join("knowledge");
            std::fs::create_dir_all(&prompt).expect("the prompt cache");
            std::fs::create_dir_all(&knowledge).expect("the knowledge base");
            for (name, days) in [("fresh", 1), ("week", 10), ("month", 30)] {
                fill(&prompt.join(name), 8 * MIB, days);
            }
            fill(&knowledge.join("documents"), 8 * MIB, 100);
            std::fs::write(cache.join("upstream-registry.json"), "{}")
                .expect("the registry cache");
            Self {
                root,
                cache,
                prompt,
                knowledge
            }
        }

        /// The bytes the prompt cache holds.
        fn prompt_bytes(&self) -> u64 {
            folder_bytes(&self.prompt)
        }

        /// The bytes the whole cache folder holds.
        fn cache_bytes(&self) -> u64 {
            folder_bytes(&self.cache)
        }
    }

    /// Create `path` holding `bytes`, last written `days` ago.
    fn fill(path: &Path, bytes: u64, days: u64) {
        std::fs::create_dir_all(path).expect("the subtree");
        let leaf = path.join("block.bin");
        let file = std::fs::File::create(&leaf).expect("the block");
        file.set_len(bytes).expect("the size");
        age(&leaf, days);
        age(path, days);
    }

    /// Set the last write and last read of `path` to `days` ago.
    fn age(path: &Path, days: u64) {
        let stamp = std::time::SystemTime::now()
            .checked_sub(std::time::Duration::from_secs(days * DAY))
            .expect("the stamp");
        let times = std::fs::FileTimes::new()
            .set_accessed(stamp)
            .set_modified(stamp);
        std::fs::File::open(path)
            .and_then(|file| file.set_times(times))
            .expect("the age");
    }

    #[test]
    fn the_size_reader_measures_everything_under_the_folder() {
        let dir = tempfile::tempdir().expect("the fixture folder");
        let deep = dir.path().join("a").join("b");
        std::fs::create_dir_all(&deep).expect("the folders");
        std::fs::write(dir.path().join("one.bin"), [0u8; 1024]).expect("the file");
        std::fs::write(deep.join("two.bin"), [0u8; 2048]).expect("the file");
        assert_eq!(folder_bytes(dir.path()), 3072);
        assert_eq!(folder_bytes(&dir.path().join("missing")), 0);
    }

    #[test]
    fn the_fixture_tree_sits_inside_the_temporary_folder() {
        let fixture = Fixture::full();
        assert!(fixture.cache.starts_with(fixture.root.path()));
        assert!(fixture.prompt.starts_with(fixture.root.path()));
        assert!(fixture.knowledge.starts_with(fixture.root.path()));
    }

    #[test]
    fn the_prune_deletes_the_oldest_subtree_first() {
        let fixture = Fixture::full();
        let total = fixture.cache_bytes();
        let budget = total - 16 * MIB;
        let pruned = prune_to_budget(&fixture.cache, &fixture.prompt, budget).expect("the prune");
        assert_eq!(
            pruned
                .removed
                .iter()
                .map(|path| path.file_name().expect("the name"))
                .collect::<Vec<_>>(),
            vec![std::ffi::OsStr::new("month"), std::ffi::OsStr::new("week")]
        );
        assert_eq!(pruned.freed_bytes, 16 * MIB);
        assert!(
            fixture.prompt.join("fresh").is_dir(),
            "the newest subtree stays"
        );
        assert_eq!(pruned.remaining_bytes, fixture.cache_bytes());
    }

    #[test]
    fn the_prune_stops_under_the_budget() {
        let fixture = Fixture::full();
        let budget = fixture.cache_bytes() - 8 * MIB;
        let pruned = prune_to_budget(&fixture.cache, &fixture.prompt, budget).expect("the prune");
        assert!(pruned.under_budget, "{} > {budget}", pruned.remaining_bytes);
        assert_eq!(pruned.remaining_bytes, budget);
        assert_eq!(pruned.removed.len(), 1, "one deletion is enough");
        assert!(fixture.prompt.join("week").is_dir());
        assert!(fixture.prompt.join("fresh").is_dir());
    }

    #[test]
    fn the_prune_reports_the_figures_when_it_cannot_get_under() {
        let fixture = Fixture::full();
        let prompt = fixture.prompt_bytes();
        let pruned = prune_to_budget(&fixture.cache, &fixture.prompt, 0).expect("the prune");
        assert!(!pruned.under_budget);
        assert_eq!(pruned.removed.len(), 3, "every prompt-cache subtree goes");
        assert_eq!(pruned.freed_bytes, prompt);
        assert_eq!(pruned.remaining_bytes, fixture.cache_bytes());
        assert!(pruned.remaining_bytes > 0);
    }

    #[test]
    fn the_prune_never_touches_a_sibling_of_the_prompt_cache() {
        let fixture = Fixture::full();
        let knowledge_bytes = folder_bytes(&fixture.knowledge);
        let registry = fixture.cache.join("upstream-registry.json");
        let pruned = prune_to_budget(&fixture.cache, &fixture.prompt, 0).expect("the prune");
        assert!(fixture.knowledge.is_dir(), "the knowledge base survives");
        assert!(!pruned.removed.contains(&fixture.knowledge));
        assert_eq!(folder_bytes(&fixture.knowledge), knowledge_bytes);
        assert!(registry.is_file(), "the upstream registry cache survives");
    }

    #[test]
    fn the_prune_deletes_nothing_when_the_prompt_cache_is_the_whole_folder() {
        let fixture = Fixture::full();
        let pruned =
            prune_to_budget(&fixture.cache, &fixture.cache, 0).expect("the prune deletes nothing");
        assert!(pruned.removed.is_empty(), "{:?}", pruned.removed);
        assert_eq!(pruned.freed_bytes, 0);
        assert!(fixture.knowledge.is_dir());
        assert!(fixture.prompt.join("month").is_dir());
        assert!(!pruned.under_budget);
    }

    #[test]
    fn the_atomic_write_leaves_no_temporary_behind() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("status.env");
        write_atomic(&path, "SCHEMA=1\n").expect("write");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "SCHEMA=1\n");
        let leftovers: Vec<_> = read_dir(dir.path())
            .expect("read dir")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name() != "status.env")
            .collect();
        assert!(leftovers.is_empty());
    }
}
