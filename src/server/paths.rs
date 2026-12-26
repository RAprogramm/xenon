// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The folders the server logs and widget files live in.

use std::{
    fs::{OpenOptions, create_dir_all, read_dir, remove_file},
    io::Write,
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

/// The number of start logs the folder keeps.
pub const RUN_LOGS_KEPT: usize = 10;

/// Remove the files the predicate names, older than the newest `keep` of
/// them, in a folder.
///
/// # Arguments
///
/// * `dir` — the folder the files live in.
/// * `keep` — how many of the newest matching files stay.
/// * `named` — picks the files the trim owns.
///
/// # Errors
///
/// Returns an error when the folder cannot be read.
fn trim_oldest(dir: &Path, keep: usize, named: fn(&std::fs::DirEntry) -> bool) -> AppResult<()> {
    let mut kept: Vec<(std::time::SystemTime, std::path::PathBuf)> = read_dir(dir)?
        .filter_map(Result::ok)
        .filter(&named)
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
    trim_oldest(dir, keep, |_| true)
}

/// Remove the start logs older than the newest [`RUN_LOGS_KEPT`] of them.
///
/// The trim owns every start log the machine writes — `run-`, `start-` and
/// `serve-` prefixes — and leaves every other file of the folder alone.
///
/// # Arguments
///
/// * `dir` — the folder the start logs live in.
///
/// # Errors
///
/// Returns an error when the folder cannot be read.
pub fn trim_run_logs(dir: &Path) -> AppResult<()> {
    trim_oldest(dir, RUN_LOGS_KEPT, |entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        ["run-", "start-", "serve-"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
            && entry
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("log"))
    })
}

/// A fresh timestamped log file under the log directory, created empty.
///
/// The file exists before the trim runs, so the folder never keeps more
/// than the newest [`RUN_LOGS_KEPT`] start logs once a start names its log.
///
/// # Arguments
///
/// * `prefix` — the leading part of the file name.
///
/// # Errors
///
/// Returns an error when the log directory or the file cannot be created.
pub fn new_log_file(prefix: &str) -> AppResult<std::path::PathBuf> {
    let dir = log_dir();
    create_dir_all(&dir)?;
    let path = dir.join(format!(
        "{prefix}-{}.log",
        jiff::ZonedDateTime::now().strftime("%Y-%m-%d-%H-%M-%S")
    ));
    OpenOptions::new().create(true).append(true).open(&path)?;
    Ok(path)
}

/// The bytes of the launcher's error output the failure report reads.
///
/// A container that ran for hours can leave a stderr file of gigabytes; the
/// report names the last words, so [`read_stderr_tail`] bounds the read with
/// this tail and never eats the memory of the machine that just failed.
pub const STDERR_TAIL: usize = 64 * 1024;

/// The last [`STDERR_TAIL`] bytes of an open file, as a lossy string.
///
/// # Errors
///
/// Returns an error when the file cannot be seeked or read.
pub fn read_stderr_tail(file: &mut std::fs::File) -> AppResult<String> {
    use std::io::{Read, Seek, SeekFrom};
    let start = file
        .metadata()?
        .len()
        .saturating_sub(u64::try_from(STDERR_TAIL).unwrap_or(u64::MAX));
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Append the launcher's own error output to the log the start named.
///
/// A container that never starts prints nothing, so the file the reader is
/// pointed at would stay empty without this. A failure to append stays
/// silent: the error already carries the reason.
///
/// # Arguments
///
/// * `path` — the log file the start named.
/// * `stderr` — the standard error the launcher captured.
pub fn record_launcher_stderr(path: &Path, stderr: &str) {
    if stderr.trim().is_empty() {
        return;
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{stderr}");
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, OpenOptions, remove_file},
        io::Write,
        time::{Duration, SystemTime}
    };

    use super::{STDERR_TAIL, new_log_file, trim_kept_recordings, trim_run_logs};

    #[test]
    fn test_new_log_file() {
        let path = new_log_file("test").unwrap();
        assert!(path.to_string_lossy().contains("test-"));
        assert!(path.to_string_lossy().ends_with(".log"));
        remove_file(&path).ok();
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

    /// The sorted file names a folder holds.
    fn names_in(dir: &std::path::Path) -> Vec<String> {
        let mut left: Vec<String> = fs::read_dir(dir)
            .expect("the folder reads")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        left
    }

    #[test]
    fn the_stderr_tail_reads_only_the_last_bytes() {
        let mut file = tempfile::tempfile().expect("the file");
        let noise = "x".repeat(STDERR_TAIL * 2);
        file.write_all(noise.as_bytes()).expect("the noise");
        file.write_all(b"the last words").expect("the tail");
        let tail = super::read_stderr_tail(&mut file).expect("the tail reads");
        assert!(tail.ends_with("the last words"));
        assert!(tail.len() <= STDERR_TAIL + "the last words".len());
        assert!(tail.starts_with('x'));
    }

    #[test]
    fn only_the_newest_kept_recordings_stay() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        aged(dir.path(), "failed-1.wav", 1_000);
        aged(dir.path(), "failed-2.wav", 2_000);
        aged(dir.path(), "failed-3.wav", 3_000);
        trim_kept_recordings(dir.path(), 2).expect("the trim runs");
        let left = names_in(dir.path());
        assert_eq!(left, ["failed-2.wav", "failed-3.wav"]);
    }

    #[test]
    fn only_the_newest_start_logs_stay() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        for i in 1..=12 {
            aged(dir.path(), &format!("run-{i:02}.log"), i * 100);
        }
        aged(dir.path(), "start-flash.log", 1_300);
        aged(dir.path(), "crash-guard.log", 99_999);
        trim_run_logs(dir.path()).expect("the trim runs");
        let left = names_in(dir.path());
        assert_eq!(left.len(), 11);
        assert!(left.contains(&"crash-guard.log".to_string()));
        assert!(left.contains(&"start-flash.log".to_string()));
        assert!(left.contains(&"run-12.log".to_string()));
        assert!(!left.contains(&"run-01.log".to_string()));
        assert!(!left.contains(&"run-03.log".to_string()));
    }
}
