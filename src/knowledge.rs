// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The local knowledge base, written by the server's author.
//!
//! `xenon learn` walks the official agent map (`llms.txt`), downloads every
//! raw markdown page it lists, and keeps them under the cache directory
//! with a manifest. The MCP `docs` tool reads this base, so an agent asks
//! about the server and gets the author's words, offline.

use std::{
    fs::{File, OpenOptions, create_dir_all, read_to_string, write},
    os::unix::io::AsRawFd,
    path::Path,
    time::Duration
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    cli::output::warn,
    error::{AppError, AppResult},
    http::{client_with_timeout, get},
    paths::{cache_dir, write_atomic},
    registry::upstream::DOCS_ROOT
};

pub mod chunks;
pub mod community;
pub mod upstream;

/// How long one fetch may take, for the modules that ride the learn run.
pub(crate) const fn page_timeout() -> Duration {
    PAGE_TIMEOUT
}

/// How long the local pages stay fresh, like the registry cache.
const KNOWLEDGE_TTL_SECS: u64 = 24 * 60 * 60;

/// The fetch timeout of one page.
const PAGE_TIMEOUT: Duration = Duration::from_secs(30);

/// The root of the upstream repository, the parent of the docs root.
fn repo_root() -> String {
    DOCS_ROOT.trim_end_matches("/docs").to_string()
}

/// The address of the official agent map.
fn llms_url() -> String {
    format!("{}/llms.txt", repo_root())
}

/// One page of the knowledge base.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page {
    /// The title the map gives the page.
    pub title:  String,
    /// The raw markdown address the page is read from.
    pub url:    String,
    /// The local file name under the knowledge directory.
    pub file:   String,
    /// The sha256 of the stored text.
    pub sha256: String
}

/// The manifest of the knowledge base.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Manifest {
    /// When the base was last fully refreshed, in seconds since the epoch.
    /// A targeted retry preserves it: the stamp says when the base was last
    /// complete, not the time of the last attempt.
    pub fetched_at: u64,
    /// The addresses of the pages the last run failed to download. They
    /// keep the base from reading fresh, and the next run fetches them —
    /// with the map pages the manifest does not carry — until they land.
    #[serde(default)]
    pub failed:     Vec<String>,
    /// The pages the base holds.
    pub pages:      Vec<Page>
}

/// The directory the knowledge base lives in.
#[must_use]
pub fn knowledge_dir() -> std::path::PathBuf {
    cache_dir().join("knowledge")
}

/// The path of the manifest.
pub(crate) fn manifest_path() -> std::path::PathBuf {
    knowledge_dir().join("manifest.json")
}

/// The manifest on disk, empty when the base was never built.
#[must_use]
pub fn manifest() -> Manifest {
    read_manifest(&manifest_path())
}

/// The manifest at one path, empty when nothing readable sits there.
fn read_manifest(path: &Path) -> Manifest {
    read_to_string(path)
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
}

/// Whether the base is fresh enough to answer without a refresh.
///
/// A base whose last run left a page behind reads not fresh: the next
/// refresh runs and fetches the pages the last run failed, with the map
/// pages the manifest does not carry, so the base heals without
/// re-downloading what already landed.
#[must_use]
pub fn is_fresh(now: u64) -> bool {
    let manifest = manifest();
    manifest.fetched_at > 0
        && now.saturating_sub(manifest.fetched_at) <= KNOWLEDGE_TTL_SECS
        && manifest.failed.is_empty()
}

/// The seconds the base has been stale, for the messages.
#[must_use]
pub fn stale_secs(now: u64) -> u64 {
    now.saturating_sub(manifest().fetched_at)
}

/// Refresh the base: read the agent map, download the pages it lists, store
/// all.
///
/// A page that fails keeps the previous copy on disk, so an offline machine
/// keeps the base it has, and its address joins the manifest's failed list.
/// The run fetches every page the map lists when it is forced, or when the
/// last complete refresh has grown stale; otherwise it is a targeted retry
/// of the failed pages, the map pages the manifest does not carry, and the
/// pages whose cached file is gone, so the base heals without re-downloading
/// what already landed. The failed
/// list keeps the base from reading fresh: a full refresh stores the current
/// time, a targeted retry preserves the stamp of the last complete refresh,
/// so a page that keeps failing does not push the next full refresh further
/// away — when the stamp grows stale, the base rebuilds from scratch. The
/// manifest replaces the pages the map lists and keeps the ones the other
/// writers own — the digests of the added models and the upstream research —
/// because their files stay on disk and the search answers from the
/// manifest.
///
/// # Arguments
///
/// * `now` — the current time in seconds since the epoch.
/// * `force` — fetch every page even when the base is fresh.
///
/// # Errors
///
/// Returns an error when the agent map cannot be read.
pub async fn refresh(now: u64, force: bool) -> AppResult<Vec<Page>> {
    let map = fetch_text(&llms_url()).await?;
    let pages = parse_map(&map);
    if pages.is_empty() {
        return Err(AppError::Generic {
            message: "The agent map carries no pages — nothing to learn.".to_string()
        });
    }
    let dir = knowledge_dir();
    create_dir_all(&dir)?;
    let listed = pages
        .iter()
        .map(|page| page.file.clone())
        .collect::<Vec<String>>();
    let map_urls = pages
        .iter()
        .map(|page| page.url.clone())
        .collect::<Vec<String>>();
    let previous = manifest();
    let targets = retry_targets(pages, &previous, &dir, now, force);
    let mut stored = Vec::new();
    let mut failed = Vec::new();
    for mut page in targets {
        match fetch_text(&page.url).await {
            Ok(text) => {
                let mut hasher = Sha256::new();
                hasher.update(text.as_bytes());
                page.sha256 = hex::encode(hasher.finalize());
                let path = dir.join(&page.file);
                write(&path, &text)?;
                stored.push(page);
            }
            Err(error) => {
                warn(&format!("The page {} did not load: {error}", page.url));
                failed.push(page.url);
            }
        }
    }
    store_manifest(
        refresh_stamp(previous.fetched_at, now, force),
        stored.clone(),
        &listed,
        &map_urls,
        &failed,
        &dir,
        &manifest_path()
    )?;
    Ok(stored)
}

/// Whether the run is a full refresh: the forced run, and the run whose
/// last complete refresh has grown stale. Otherwise the run is a targeted
/// retry and preserves the stamp.
const fn full_refresh(previous: u64, now: u64, force: bool) -> bool {
    force || now.saturating_sub(previous) > KNOWLEDGE_TTL_SECS
}

/// The pages a run downloads: every page the map lists on a full refresh,
/// and on a targeted retry the pages the last run failed, the pages the
/// current map lists that the manifest does not carry, and the pages whose
/// cached file is gone from the knowledge directory, so a page deleted
/// outside the refresh is fetched again instead of waiting for the next full
/// refresh. A page the map gained while the base heals does not wait either.
/// A failed page the current map no longer lists leaves the retry on its own.
fn retry_targets(
    pages: Vec<Page>,
    previous: &Manifest,
    dir: &Path,
    now: u64,
    force: bool
) -> Vec<Page> {
    if full_refresh(previous.fetched_at, now, force) {
        return pages;
    }
    pages
        .into_iter()
        .filter(|page| {
            previous.failed.contains(&page.url)
                || !previous.pages.iter().any(|known| known.url == page.url)
                || !dir.join(&page.file).exists()
        })
        .collect()
}

/// The stamp the run stores: the current time on a full refresh, and the
/// stamp of the last complete refresh on a targeted retry — a retry that
/// stamped its own time would push the next full refresh further away with
/// every failure.
const fn refresh_stamp(previous: u64, now: u64, force: bool) -> u64 {
    if full_refresh(previous, now, force) {
        now
    } else {
        previous
    }
}

/// The manifest lock: a sidecar file beside the manifest that serializes the
/// read-modify-write cycles of every writer — the refresh, the research, and
/// the community cards.
///
/// The lock lives in a sidecar file: the manifest itself is replaced by
/// rename, and a lock taken on it would not survive the write.
///
/// # Notes
///
/// - SAFETY: the descriptor belongs to the open file and stays valid for the
///   call; the kernel drops the lock when the file closes.
///
/// # Errors
///
/// Returns an error when the lock file cannot be opened or locked.
pub(crate) fn lock_manifest(path: &Path) -> AppResult<File> {
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    let status = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
    if status == 0 {
        Ok(file)
    } else {
        Err(std::io::Error::last_os_error().into())
    }
}

/// The manifest a refresh stores: the pages it stored and the pages the base
/// already holds, written to `path` under the manifest lock.
///
/// The manifest is read from `path` here, at the write, and not from a
/// snapshot the run took before the downloads: a concurrent `xenon learn` or
/// `xenon update` commits the research and the community entries while the
/// pages are downloading, and a merge against the older snapshot would drop
/// them. The lock holds the read-modify-write pair against the other
/// writers, and the atomic write keeps a reader from ever seeing half of
/// the JSON.
fn store_manifest(
    fetched_at: u64,
    stored: Vec<Page>,
    listed: &[String],
    map_urls: &[String],
    failed: &[String],
    dir: &Path,
    path: &Path
) -> AppResult<Manifest> {
    let _lock = lock_manifest(path)?;
    let manifest = merged(
        fetched_at,
        stored,
        listed,
        map_urls,
        failed.to_vec(),
        read_manifest(path),
        dir
    );
    write_atomic(path, &serde_json::to_string_pretty(&manifest)?)?;
    Ok(manifest)
}

/// Whether a manifest page is one of the official pages: its address is a
/// raw markdown page on the web, the shape every page of the agent map
/// carries. The pages the other writers own carry an HF repository or no
/// address at all.
fn official(page: &Page) -> bool {
    page.url.starts_with("http") && page.url.to_lowercase().ends_with(".md")
}

/// The manifest a refresh writes: the pages it stored, then the pages the
/// stored manifest held that the base still owns.
///
/// A carried page survives only when the base still owns it and its file
/// still sits in the knowledge directory. An official page the current map
/// does not list is gone — the map owns those pages, and a page it no
/// longer lists leaves the base — while the pages the other writers own,
/// the digests of the added models and the upstream research, are not in
/// the map and carry over while their files stay on disk: the search
/// answers from the manifest, and a page it does not list is a page no one
/// can ask for. A page whose file was deleted outside the refresh leaves
/// the manifest too, because `read_page` cannot answer for a file that is
/// not there.
///
/// The failed list keeps the addresses the stored manifest left unresolved
/// that this run did not fetch and the current map still lists, so a
/// concurrent refresh's failure is not dropped, and adds this run's own
/// failures. A failure the map no longer lists leaves the list with its
/// page.
fn merged(
    fetched_at: u64,
    stored: Vec<Page>,
    listed: &[String],
    map_urls: &[String],
    run_failed: Vec<String>,
    previous: Manifest,
    dir: &Path
) -> Manifest {
    let Manifest {
        pages: previous_pages,
        failed: previous_failed,
        ..
    } = previous;
    let carried = previous_pages
        .into_iter()
        .filter(|known| !stored.iter().any(|page| page.file == known.file))
        .filter(|known| !official(known) || listed.contains(&known.file))
        .filter(|known| dir.join(&known.file).exists())
        .collect::<Vec<Page>>();
    let stored_urls: Vec<String> = stored.iter().map(|page| page.url.clone()).collect();
    let mut failed: Vec<String> = previous_failed
        .into_iter()
        .filter(|url| !stored_urls.contains(url))
        .filter(|url| map_urls.contains(url))
        .collect();
    for url in run_failed {
        if !failed.contains(&url) {
            failed.push(url);
        }
    }
    let mut pages = stored;
    pages.extend(carried);
    Manifest {
        fetched_at,
        failed,
        pages
    }
}

/// The text of one stored page, by its file name.
///
/// # Errors
///
/// Returns an error when the page is not in the base.
pub fn read_page(file: &str) -> AppResult<String> {
    let path = knowledge_dir().join(file);
    read_to_string(&path).map_err(|_| AppError::Generic {
        message: format!("The page {file} is not in the knowledge base. Run `xenon learn`.")
    })
}

/// The pages whose text carries the query, with the matching passages.
///
/// Each page contributes whole chunks — the text keeps the heading and the
/// surrounding lines of the passage — up to
/// [`chunks::MAX_CHUNKS_PER_PAGE`] of them, joined into the second element.
#[must_use]
pub fn search(query: &str) -> Vec<(String, String)> {
    let needle = query.to_lowercase();
    let mut found = Vec::new();
    for page in manifest().pages {
        let Ok(text) = read_to_string(knowledge_dir().join(&page.file)) else {
            continue;
        };
        let chunks = chunks::select(&text, &needle, chunks::MAX_CHUNKS_PER_PAGE);
        if !chunks.is_empty() {
            let passages = chunks
                .iter()
                .map(|chunk| chunk.text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n");
            found.push((page.file, passages));
        }
    }
    found
}

/// The knowledge base answer to a query: the matching passages per page, or
/// the note that nothing matches.
#[must_use]
pub fn search_answer(query: &str) -> String {
    let found = search(query);
    if found.is_empty() {
        return format!("Nothing matches {query:?} in the knowledge base.");
    }
    found
        .into_iter()
        .map(|(file, lines)| format!("== {file} ==\n{lines}"))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Fetch a text resource over HTTP.
async fn fetch_text(url: &str) -> AppResult<String> {
    let client = client_with_timeout(PAGE_TIMEOUT)?;
    let response = get(&client, url, "").await?;
    let response = response.error_for_status()?;
    Ok(response.text().await?)
}

/// The pages the agent map lists: `- [Title](url)` lines with raw markdown.
fn parse_map(map: &str) -> Vec<Page> {
    let mut pages = Vec::new();
    for line in map.lines() {
        let Some(start) = line.find("](") else {
            continue;
        };
        let Some(open) = line.find('[') else {
            continue;
        };
        if open > start {
            continue;
        }
        let Some(close) = line[start..].find(')') else {
            continue;
        };
        let url = line[start + 2..start + close].to_string();
        if !url.starts_with("http") || !url.to_lowercase().ends_with(".md") {
            continue;
        }
        let title = line[open + 1..start].trim().to_string();
        let file = url.rsplit('/').next().unwrap_or("page.md").to_string();
        pages.push(Page {
            title,
            url,
            file,
            sha256: String::new()
        });
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test clock: seconds since the epoch, far from zero.
    const NOW: u64 = 200_000;

    #[test]
    fn the_map_parses_titles_urls_and_files() {
        let map = "- [Flags](https://raw.githubusercontent.com/x/main/docs/FLAGS.md): every flag\n\
                   not a link\n\
                   - [Skip me](https://example.com/page.html): not markdown";
        let pages = parse_map(map);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].title, "Flags");
        assert_eq!(
            pages[0].url,
            "https://raw.githubusercontent.com/x/main/docs/FLAGS.md"
        );
        assert_eq!(pages[0].file, "FLAGS.md");
    }

    #[test]
    fn the_repo_root_strips_the_docs_tail() {
        assert!(repo_root().ends_with("/main"));
        assert!(!repo_root().ends_with("/docs"));
        assert!(llms_url().ends_with("/main/llms.txt"));
    }

    /// One page of the manifest under test, a page the other writers own.
    fn page(file: &str) -> Page {
        Page {
            title:  file.to_string(),
            url:    String::new(),
            file:   file.to_string(),
            sha256: String::new()
        }
    }

    /// One official page of the manifest under test.
    fn official_page(file: &str) -> Page {
        Page {
            title:  file.to_string(),
            url:    official_url(file),
            file:   file.to_string(),
            sha256: String::new()
        }
    }

    /// The address of one official page under test.
    fn official_url(file: &str) -> String {
        format!("https://raw.githubusercontent.com/x/main/docs/{file}")
    }

    /// The file names of a list of pages, in order.
    fn files_targets(pages: &[Page]) -> Vec<String> {
        pages.iter().map(|page| page.file.clone()).collect()
    }

    /// One file name of the map under test.
    fn listed(file: &str) -> String {
        file.to_string()
    }

    /// The file names of the manifest pages, in order.
    fn files(manifest: &Manifest) -> Vec<String> {
        manifest
            .pages
            .iter()
            .map(|page| page.file.clone())
            .collect()
    }

    /// A knowledge directory holding one file per name given.
    fn knowledge_dir_with(names: &[&str]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("the temp dir");
        for name in names {
            write(dir.path().join(name), b"stored").expect("the carried file");
        }
        let path = dir.path().to_path_buf();
        (dir, path)
    }

    #[test]
    fn a_refresh_keeps_the_pages_the_map_does_not_list() {
        let (_dir, path) = knowledge_dir_with(&["upstream.md", "community-qwen.md"]);
        let previous = Manifest {
            fetched_at: 1,
            failed:     Vec::new(),
            pages:      vec![
                page("FLAGS.md"),
                page("upstream.md"),
                page("community-qwen.md"),
            ]
        };
        let manifest = merged(
            2,
            vec![page("FLAGS.md"), page("api.md")],
            &[listed("FLAGS.md"), listed("api.md")],
            &[],
            Vec::new(),
            previous,
            &path
        );
        assert_eq!(manifest.fetched_at, 2);
        assert_eq!(
            files(&manifest),
            [
                "FLAGS.md".to_string(),
                "api.md".to_string(),
                "upstream.md".to_string(),
                "community-qwen.md".to_string()
            ]
        );
    }

    #[test]
    fn the_map_drops_an_official_page_it_no_longer_lists() {
        let (_dir, path) = knowledge_dir_with(&["old.md"]);
        let previous = Manifest {
            fetched_at: 1,
            failed:     Vec::new(),
            pages:      vec![official_page("old.md")]
        };
        let manifest = merged(
            2,
            vec![page("api.md")],
            &[listed("api.md")],
            &[],
            Vec::new(),
            previous,
            &path
        );
        assert_eq!(files(&manifest), ["api.md".to_string()]);
    }

    #[test]
    fn an_official_page_the_map_still_lists_survives_a_failed_download() {
        let (_dir, path) = knowledge_dir_with(&["FLAGS.md"]);
        let previous = Manifest {
            fetched_at: 1,
            failed:     Vec::new(),
            pages:      vec![official_page("FLAGS.md")]
        };
        let manifest = merged(
            2,
            vec![],
            &[listed("FLAGS.md")],
            &[],
            Vec::new(),
            previous,
            &path
        );
        assert_eq!(files(&manifest), ["FLAGS.md".to_string()]);
    }

    #[test]
    fn a_carried_page_whose_file_is_gone_leaves_the_manifest() {
        let (_dir, path) = knowledge_dir_with(&["upstream.md"]);
        let previous = Manifest {
            fetched_at: 1,
            failed:     Vec::new(),
            pages:      vec![page("upstream.md"), page("gone.md")]
        };
        let manifest = merged(2, vec![], &[], &[], Vec::new(), previous, &path);
        assert_eq!(files(&manifest), ["upstream.md".to_string()]);
    }

    /// Store one manifest at a path, the way the writers of the base do.
    fn store_at(path: &Path, manifest: &Manifest) {
        write(
            path,
            serde_json::to_string(manifest).expect("the manifest json")
        )
        .expect("the manifest write");
    }

    /// The store merges against the manifest as it stands at the write, so
    /// the entry the research writer committed while the pages were
    /// downloading is in the manifest the run stores.
    #[test]
    fn an_entry_a_concurrent_writer_added_during_the_downloads_survives() {
        let (_dir, path) = knowledge_dir_with(&["FLAGS.md", "upstream.md", "site.md"]);
        let manifest_path = path.join("manifest.json");
        store_at(
            &manifest_path,
            &Manifest {
                fetched_at: 1,
                failed:     Vec::new(),
                pages:      vec![page("FLAGS.md"), page("upstream.md"), page("site.md")]
            }
        );
        let stored = store_manifest(
            2,
            vec![page("FLAGS.md")],
            &[listed("FLAGS.md")],
            &[],
            &[],
            &path,
            &manifest_path
        )
        .expect("the store");
        assert_eq!(
            files(&stored),
            [
                "FLAGS.md".to_string(),
                "upstream.md".to_string(),
                "site.md".to_string()
            ]
        );
        assert_eq!(read_manifest(&manifest_path).pages.len(), 3);
    }

    /// A manifest of a base that landed complete one window ago.
    fn recent_manifest(failed: Vec<String>, pages: Vec<Page>) -> Manifest {
        Manifest {
            fetched_at: NOW - 10,
            failed,
            pages
        }
    }

    #[test]
    fn a_clean_run_downloads_every_listed_page() {
        let pages = vec![page("FLAGS.md"), page("api.md")];
        assert_eq!(
            retry_targets(pages, &Manifest::default(), Path::new(""), NOW, false).len(),
            2
        );
    }

    #[test]
    fn a_run_after_a_failure_downloads_only_the_failed_pages() {
        let pages = vec![
            official_page("FLAGS.md"),
            official_page("api.md"),
            official_page("guide.md"),
        ];
        let previous = recent_manifest(
            vec![official_url("api.md")],
            vec![official_page("FLAGS.md"), official_page("guide.md")]
        );
        let (_dir, path) = knowledge_dir_with(&["FLAGS.md", "guide.md"]);
        let targets = retry_targets(pages, &previous, &path, NOW, false);
        assert_eq!(files_targets(&targets), ["api.md".to_string()]);
    }

    #[test]
    fn a_failed_page_the_map_no_longer_lists_leaves_the_retry() {
        let pages = vec![official_page("api.md")];
        let previous =
            recent_manifest(vec![official_url("gone.md")], vec![official_page("api.md")]);
        let (_dir, path) = knowledge_dir_with(&["api.md"]);
        let targets = retry_targets(pages, &previous, &path, NOW, false);
        assert!(targets.is_empty());
    }

    #[test]
    fn a_forced_run_fetches_every_page_even_with_failures() {
        let pages = vec![official_page("FLAGS.md"), official_page("api.md")];
        let previous = recent_manifest(
            vec![official_url("api.md")],
            vec![official_page("FLAGS.md")]
        );
        let targets = retry_targets(pages, &previous, Path::new(""), NOW, true);
        assert_eq!(
            files_targets(&targets),
            ["FLAGS.md".to_string(), "api.md".to_string()]
        );
    }

    #[test]
    fn an_expired_base_fetches_every_page_even_with_failures() {
        let pages = vec![official_page("FLAGS.md"), official_page("api.md")];
        let previous = Manifest {
            fetched_at: NOW - KNOWLEDGE_TTL_SECS - 1,
            failed:     vec![official_url("api.md")],
            pages:      vec![official_page("FLAGS.md")]
        };
        let targets = retry_targets(pages, &previous, Path::new(""), NOW, false);
        assert_eq!(
            files_targets(&targets),
            ["FLAGS.md".to_string(), "api.md".to_string()]
        );
    }

    #[test]
    fn a_retry_fetches_a_map_page_the_manifest_does_not_carry() {
        let pages = vec![official_page("FLAGS.md"), official_page("guide.md")];
        let previous = recent_manifest(Vec::new(), vec![official_page("FLAGS.md")]);
        let (_dir, path) = knowledge_dir_with(&["FLAGS.md"]);
        let targets = retry_targets(pages, &previous, &path, NOW, false);
        assert_eq!(files_targets(&targets), ["guide.md".to_string()]);
    }

    /// A page the manifest carries but whose cached file is gone is fetched
    /// again on a targeted retry, so a page deleted outside the refresh is
    /// repaired without waiting for the next full refresh.
    #[test]
    fn a_retry_fetches_a_carried_page_whose_file_is_gone() {
        let pages = vec![official_page("FLAGS.md"), official_page("api.md")];
        let previous = recent_manifest(
            Vec::new(),
            vec![official_page("FLAGS.md"), official_page("api.md")]
        );
        let (_dir, path) = knowledge_dir_with(&["FLAGS.md"]);
        let targets = retry_targets(pages, &previous, &path, NOW, false);
        assert_eq!(files_targets(&targets), ["api.md".to_string()]);
    }

    #[test]
    fn a_targeted_retry_preserves_the_complete_refresh_stamp() {
        assert_eq!(refresh_stamp(NOW - 10, NOW, false), NOW - 10);
        assert_eq!(refresh_stamp(NOW - KNOWLEDGE_TTL_SECS - 1, NOW, false), NOW);
        assert_eq!(refresh_stamp(NOW - 10, NOW, true), NOW);
    }

    #[test]
    fn the_store_keeps_the_failed_list_of_the_run() {
        let (_dir, path) = knowledge_dir_with(&["FLAGS.md"]);
        let manifest_path = path.join("manifest.json");
        store_at(
            &manifest_path,
            &Manifest {
                fetched_at: 1,
                failed:     Vec::new(),
                pages:      vec![official_page("FLAGS.md")]
            }
        );
        let stored = store_manifest(
            2,
            vec![],
            &[listed("FLAGS.md")],
            &[],
            &[official_url("api.md")],
            &path,
            &manifest_path
        )
        .expect("the store");
        assert_eq!(stored.failed, vec![official_url("api.md")]);
        assert_eq!(read_manifest(&manifest_path).failed.len(), 1);
    }

    /// A failure the stored manifest left unresolved survives a run that did
    /// not fetch it, while the map still lists the page, so a concurrent
    /// refresh's failure is not dropped.
    #[test]
    fn a_retained_failure_survives_a_run_that_did_not_fetch_it() {
        let (_dir, path) = knowledge_dir_with(&["FLAGS.md"]);
        let previous = Manifest {
            fetched_at: 1,
            failed:     vec![official_url("api.md")],
            pages:      vec![official_page("FLAGS.md")]
        };
        let manifest = merged(
            2,
            vec![official_page("FLAGS.md")],
            &[listed("FLAGS.md"), listed("api.md")],
            &[official_url("FLAGS.md"), official_url("api.md")],
            Vec::new(),
            previous,
            &path
        );
        assert_eq!(manifest.failed, vec![official_url("api.md")]);
    }

    /// A failure whose page the map no longer lists leaves the failed list
    /// with its page.
    #[test]
    fn a_failure_the_map_no_longer_lists_leaves_the_failed_list() {
        let (_dir, path) = knowledge_dir_with(&[]);
        let previous = Manifest {
            fetched_at: 1,
            failed:     vec![official_url("gone.md")],
            pages:      vec![]
        };
        let manifest = merged(
            2,
            vec![],
            &[listed("FLAGS.md")],
            &[official_url("FLAGS.md")],
            Vec::new(),
            previous,
            &path
        );
        assert!(
            manifest.failed.is_empty(),
            "the map dropped the page: {:?}",
            manifest.failed
        );
    }
}
