// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The raw log's noise: the podman envelope wrapped around every line, and
//! the chatter the runtime fills the log with that is never worth showing.

/// The clock of a podman log line: the `HH:MM:SS` of its envelope time,
/// empty when the line carries no podman prefix.
///
/// # Arguments
///
/// * `line` — one raw log line, as written by the container runtime.
#[must_use]
pub fn podman_time(line: &str) -> &str {
    let mut fields = line.splitn(4, ' ');
    let (Some(time), Some(_), Some("F"), Some(_)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return "";
    };
    time.get(11..19).unwrap_or(time)
}

/// Strip the `<time> <stream> F ` prefix from a podman log line.
///
/// When the line has no podman prefix, it is returned as-is.
pub fn strip_podman_prefix(line: &str) -> &str {
    let mut fields = line.splitn(4, ' ');
    let (Some(_), Some(_), Some("F"), Some(rest)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return line;
    };
    rest
}

/// Whether a line is pure noise that should never be shown.
///
/// # Notes
///
/// - The container runtime warning about OOM score adjustment.
/// - Halogen checking every model file against its record (once per model,
///   repeated at every start — pure noise).
/// - The NPU stall watchdog notice — one-off, not useful in the widget.
/// - NPU API registration lines carry a long bucket list that is noise.
/// - Uvicorn lifecycle boilerplate that adds nothing beyond "started/stopped".
pub fn is_noise(content: &str) -> bool {
    let c = content;
    if c.contains("oom_score_adj") {
        return true;
    }
    if c.contains("files checked against this image's record") {
        return true;
    }
    if c.contains("stall watchdog on") {
        return true;
    }
    if c.contains("buckets u0") || c.contains("queues on the NPU engine") {
        return true;
    }
    if c.contains("Started server process")
        || c.contains("Waiting for application startup")
        || c.contains("Waiting for application shutdown")
        || c.contains("Finished server process")
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use crate::cli::handlers::pretty_log::entries;

    /// The kept entry texts of the raw log, one per line — what the pretty
    /// view shows, minus the colours.
    fn pretty(raw: &str) -> String {
        entries(raw)
            .into_iter()
            .map(|entry| entry.text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn drops_oom_score_adj_noise() {
        let raw = "2026-12-16T12:53:46.155294346+07:00 stderr F halogen: oom_score_adj 200 -> 500: if the host runs out of memory\n";
        assert_eq!(pretty(raw), "");
    }

    #[test]
    fn drops_file_check_noise() {
        let raw = "2026-12-16T12:53:48.430958571+07:00 stdout F halogen npu: decider-0.8b: 32 files checked against this image's record\n";
        assert_eq!(pretty(raw), "");
    }

    #[test]
    fn drops_buckets_noise() {
        let raw = "2026-12-16T12:53:51.006549857+07:00 stdout F npu_api: decider-0.8b on the NPU engine at 127.0.0.1:8740 (buckets u0, u1, u10; contexts 4)\n";
        assert_eq!(pretty(raw), "");
    }
}
