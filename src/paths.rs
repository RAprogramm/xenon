// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The folders Xenon keeps its own files in, and the atomic write they share.

use std::path::PathBuf;

#[cfg(test)]
mod tests {
    use std::{
        fs::{create_dir_all, metadata, read_dir, write},
        path::Path
    };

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
            create_dir_all(&prompt).expect("the prompt cache");
            create_dir_all(&knowledge).expect("the knowledge base");
            for (name, days) in [("fresh", 1), ("week", 10), ("month", 30)] {
                fill(&prompt.join(name), 8 * MIB, days);
            }
            fill(&knowledge.join("documents"), 8 * MIB, 100);
            write(cache.join("upstream-registry.json"), "{}").expect("the registry cache");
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
        create_dir_all(path).expect("the subtree");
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
        create_dir_all(&deep).expect("the folders");
        write(dir.path().join("one.bin"), [0u8; 1024]).expect("the file");
        write(deep.join("two.bin"), [0u8; 2048]).expect("the file");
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

mod disk;
mod pruned;

pub use disk::{
    cache_dir, folder_bytes, prompt_cache_dir, prune_to_budget, write_atomic, write_private_atomic
};
pub use pruned::Pruned;
