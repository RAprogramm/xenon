// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The status document of the widget: the flat `KEY=value` file and the
//! rates it carries between refreshes.

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, OpenOptions},
        path::Path,
        time::{Duration, SystemTime}
    };

    use super::{
        cadence::{Cadence, cadence},
        files::{OPEN_SECS_DEFAULT, widget_secs}
    };
    use crate::config::{Config, fields::try_set_all};

    /// A file in `dir`, aged by the given number of seconds.
    fn aged(dir: &Path, name: &str, secs: u64) {
        let path = dir.join(name);
        fs::write(&path, "").expect("the file is written");
        let moment = SystemTime::now() - Duration::from_secs(secs);
        OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("the file opens")
            .set_modified(moment)
            .expect("the age is set");
    }

    /// A directory of its own for one test, removed when the test ends.
    fn sandbox(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("widget-cadence-{name}-"))
            .tempdir()
            .expect("the directory is created")
    }

    #[test]
    fn a_fresh_heartbeat_asks_for_the_full_document() {
        let dir = sandbox("fresh");
        aged(dir.path(), "open", 0);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Full));
    }

    #[test]
    fn a_stale_heartbeat_with_a_fresh_bar_writes_nothing() {
        let dir = sandbox("stale-fresh-bar");
        aged(dir.path(), "open", 30);
        aged(dir.path(), "bar.env", 1);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Skip));
    }

    #[test]
    fn a_stale_heartbeat_with_an_aged_bar_asks_for_the_bar() {
        let dir = sandbox("stale-aged-bar");
        aged(dir.path(), "open", 30);
        aged(dir.path(), "bar.env", 3);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Bar));
    }

    #[test]
    fn a_missing_heartbeat_keeps_the_full_document_at_the_closed_interval() {
        let dir = sandbox("no-heartbeat");
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Full));
        aged(dir.path(), "status.env", 1);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Skip));
        aged(dir.path(), "status.env", 3);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Full));
    }

    #[test]
    fn a_configured_interval_wins_over_the_default() {
        let mut config = Config::default();
        try_set_all(&mut config, "WIDGET_OPEN_SECS", "2", "test").expect("the value fits");
        assert_eq!(
            widget_secs(&config, "WIDGET_OPEN_SECS", OPEN_SECS_DEFAULT),
            2
        );
    }
}

mod cadence;
mod files;

pub use files::{OPEN_SECS_DEFAULT, widget_secs, write_files};
