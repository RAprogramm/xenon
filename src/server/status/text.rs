// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! How long ago the registry was checked, in words and minutes.

/// Print status in human-readable format.
/// Say how long ago the registry was checked, in the unit that reads best.
///
/// # Arguments
///
/// * `minutes` — the minutes since the check.
fn checked_ago(minutes: u64) -> String {
    match minutes {
        0 => "checked just now".to_string(),
        1 => "checked 1 minute ago".to_string(),
        2..=59 => format!("checked {minutes} minutes ago"),
        60..=119 => "checked 1 hour ago".to_string(),
        120..=1439 => format!("checked {} hours ago", minutes / 60),
        1440..=2879 => "checked 1 day ago".to_string(),
        _ => format!("checked {} days ago", minutes / 1440)
    }
}

/// The age of the last registry check, in the words the status uses.
pub fn update_checked_text() -> String {
    crate::registry::upstream::load_cache().map_or_else(
        || "never checked".to_string(),
        |cache| {
            let minutes = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |now| now.as_secs().saturating_sub(cache.fetched_at) / 60);
            checked_ago(minutes)
        }
    )
}

/// The age of the last registry check, in minutes, for the machine-readable
/// report. `None` when the registry was never checked.
pub fn update_checked_minutes() -> Option<u64> {
    let cache = crate::registry::upstream::load_cache()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |moment| moment.as_secs());
    Some(now.saturating_sub(cache.fetched_at) / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_hour_and_one_day_stay_singular() {
        assert_eq!(checked_ago(0), "checked just now");
        assert_eq!(checked_ago(1), "checked 1 minute ago");
        assert_eq!(checked_ago(59), "checked 59 minutes ago");
        assert_eq!(checked_ago(60), "checked 1 hour ago");
        assert_eq!(checked_ago(119), "checked 1 hour ago");
        assert_eq!(checked_ago(120), "checked 2 hours ago");
        assert_eq!(checked_ago(1439), "checked 23 hours ago");
        assert_eq!(checked_ago(1440), "checked 1 day ago");
        assert_eq!(checked_ago(2879), "checked 1 day ago");
        assert_eq!(checked_ago(2880), "checked 2 days ago");
    }
}
