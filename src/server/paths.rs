// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The folders the server logs and widget files live in.

use std::{
    fs::{create_dir_all, read_dir, remove_file},
    path::Path
};

use crate::error::AppResult;

/// The state directory of the user, with the standard fallbacks.
fn state_root() -> std::path::PathBuf {
    dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/state")))
        .unwrap_or_else(|| std::path::PathBuf::from(".local/state"))
}

/// The folder every start log lands in.
///
/// # Returns
///
/// The state directory of the user with the `xenon/logs` suffix.
#[must_use]
pub fn log_dir() -> std::path::PathBuf {
    state_root().join("xenon/logs")
}

/// The file the status samples are journaled into.
#[must_use]
pub fn metrics_file() -> std::path::PathBuf {
    state_root().join("xenon/metrics.jsonl")
}

/// The folder the widget files land in.
///
/// # Returns
///
/// The state directory of the user with the `xenon/widget` suffix.
#[must_use]
pub fn widget_dir() -> std::path::PathBuf {
    state_root().join("xenon/widget")
}

/// The folder a recording that carried no speech is kept in for diagnosis.
///
/// Recordings land here rather than in the scratch folder of one session, so
/// a failed take outlives the run that made it.
#[must_use]
pub fn voice_kept_dir() -> std::path::PathBuf {
    state_root().join("xenon/voice")
}

/// Remove the kept recordings older than the newest `keep` of them.
///
/// # Arguments
///
/// * `dir` — the folder the kept recordings live in.
/// * `keep` — how many of the newest recordings stay.
///
/// # Errors
///
/// Returns an error when the folder cannot be read.
pub fn trim_kept_recordings(dir: &Path, keep: usize) -> AppResult<()> {
    let mut kept: Vec<(std::time::SystemTime, std::path::PathBuf)> = read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    kept.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    for (_, path) in kept.into_iter().skip(keep) {
        let _ = remove_file(path);
    }
    Ok(())
}

/// A fresh timestamped log file name under the log directory.
///
/// # Arguments
///
/// * `prefix` — the leading part of the file name.
///
/// # Errors
///
/// Returns an error when the log directory cannot be created.
pub fn new_log_file(prefix: &str) -> AppResult<std::path::PathBuf> {
    let dir = log_dir();
    create_dir_all(&dir)?;
    Ok(dir.join(format!(
        "{prefix}-{}.log",
        chrono::Local::now().format("%Y-%m-%d-%H-%M-%S")
    )))
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, OpenOptions},
        time::{Duration, SystemTime}
    };

    use super::{new_log_file, trim_kept_recordings};

    #[test]
    fn test_new_log_file() {
        let path = new_log_file("test").unwrap();
        assert!(path.to_string_lossy().contains("test-"));
        assert!(path.to_string_lossy().ends_with(".log"));
    }

    /// A recording file with the given age in seconds.
    fn aged(dir: &std::path::Path, name: &str, secs: u64) {
        let path = dir.join(name);
        fs::write(&path, "wav").expect("the recording");
        let moment = SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("the file opens")
            .set_modified(moment)
            .expect("the age is set");
    }

    #[test]
    fn only_the_newest_kept_recordings_stay() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        aged(dir.path(), "failed-1.wav", 1_000);
        aged(dir.path(), "failed-2.wav", 2_000);
        aged(dir.path(), "failed-3.wav", 3_000);
        trim_kept_recordings(dir.path(), 2).expect("the trim runs");
        let mut left: Vec<String> = fs::read_dir(dir.path())
            .expect("the folder reads")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["failed-2.wav", "failed-3.wav"]);
    }
}
