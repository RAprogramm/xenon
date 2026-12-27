// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The log halves of the panel and the widget: the newest entries toned by
//! their level and cut to one clean line each.

use num_traits::ToPrimitive;

use super::{
    CAPTION_PX, LOG_CHROME_PX, LOG_ENTRY_PX, LOG_LINES_MAX, LOG_LINES_SIZED, LOG_PANEL_CHARS,
    LOG_PANEL_CHROME_PX, LOG_PANEL_LINE_PX, PANEL_HEIGHT_PX, TIGHT_GAP, WIDGET_LOG_CHARS
};
use crate::{mandara::plugin::types::Tone, state::State, tree::Tree};

/// The panel's log tab: the newest entries that fit the panel's budget,
/// each toned by its level and cut to one clean line, so the tail reads
/// as a list and never wraps into noise. A run of identical lines folds
/// into one entry carrying its count.
pub fn log_panel(t: &mut Tree, s: &State) -> u32 {
    let budget = PANEL_HEIGHT_PX - LOG_PANEL_CHROME_PX;
    let entries = fold_tail(&s.log);
    let mut used = 0.0;
    let mut rows: Vec<u32> = Vec::new();
    for entry in entries.iter().rev() {
        let height = LOG_PANEL_LINE_PX + TIGHT_GAP;
        if !rows.is_empty() && used + height > budget {
            break;
        }
        used += height;
        let node = t.text(&folded_text(entry, LOG_PANEL_CHARS), CAPTION_PX);
        t.tone(node, entry.tone);
        rows.push(node);
    }
    if rows.is_empty() {
        let hint = t.text("No log yet", CAPTION_PX);
        t.tone(hint, Tone::Muted);
        return t.column(TIGHT_GAP, &[hint]);
    }
    rows.reverse();
    t.column(TIGHT_GAP, &rows)
}

/// The log half of the widget: the newest entries, each toned by its
/// level. The count adapts to the widget height; 0 means the host sizes
/// the widget by its content. A run of identical lines folds into one
/// entry carrying its count.
pub fn log_body(t: &mut Tree, log: &str, height: f32) -> u32 {
    let entries = fold_tail(log);
    if entries.is_empty() {
        let hint = t.text("No log yet", CAPTION_PX);
        t.tone(hint, Tone::Muted);
        return t.column(TIGHT_GAP, &[hint]);
    }
    let shown = if height == 0.0 {
        LOG_LINES_SIZED
    } else {
        ((height - LOG_CHROME_PX) / LOG_ENTRY_PX)
            .floor()
            .max(0.0)
            .to_usize()
            .unwrap_or(0)
            .clamp(3, LOG_LINES_MAX)
    }
    .min(entries.len());
    let rows = entries
        .iter()
        .rev()
        .take(shown)
        .rev()
        .map(|entry| {
            let node = t.text(&folded_text(entry, WIDGET_LOG_CHARS), CAPTION_PX);
            t.tone(node, entry.tone);
            node
        })
        .collect::<Vec<u32>>();
    t.column(TIGHT_GAP, &rows)
}

/// One entry of the folded tail: the line's text, its level tone, and how
/// many identical lines ran together.
struct FoldedEntry {
    /// The text without the level prefix.
    text:  String,
    /// The Mandara tone for the line.
    tone:  Tone,
    /// How many identical lines the entry stands for.
    count: usize
}

/// Fold a log tail into entries: a run of identical lines becomes one
/// entry carrying the run's length, so the tail reads as a list instead
/// of a wall of repetitions. Identical lines carry one prefix, so the
/// tone of the run is the tone of its first line.
fn fold_tail(log: &str) -> Vec<FoldedEntry> {
    let mut out: Vec<FoldedEntry> = Vec::new();
    let mut last = "";
    for line in log.lines() {
        if line == last {
            if let Some(entry) = out.last_mut() {
                entry.count += 1;
            }
            continue;
        }
        last = line;
        let entry = level_prefix(line);
        out.push(FoldedEntry {
            text:  entry.text,
            tone:  entry.tone,
            count: 1
        });
    }
    out
}

/// One folded entry as a line: its text cut to `max`, with the run count
/// when the tail repeated it.
fn folded_text(entry: &FoldedEntry, max: usize) -> String {
    let text = truncate(&entry.text, max);
    if entry.count > 1 {
        format!("{text} ×{}", entry.count)
    } else {
        text
    }
}

/// One log line split into its text and its level tone.
struct LogEntry {
    /// The text without the level prefix.
    text: String,
    /// The Mandara tone for the line.
    tone: Tone
}

/// Split a widget log line into its text and tone by its level prefix.
///
/// The prefixes are the ones `xenon widget` writes: `✖`, `▲`, `●` and `•`,
/// with two leading spaces for a line the formatter keeps without a level.
fn level_prefix(line: &str) -> LogEntry {
    let (prefix, rest) = line.split_once(' ').unwrap_or(("", line));
    let tone = match prefix.trim() {
        "\u{2716}" => Tone::Error,
        "\u{25b2}" => Tone::Warning,
        "\u{25cf}" => Tone::Success,
        "\u{2022}" => Tone::Normal,
        _ => Tone::Muted
    };
    LogEntry {
        text: rest.trim().to_string(),
        tone
    }
}

/// The entry text cut to one line: whole characters, an ellipsis at the end.
fn truncate(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    let mut cut: String = value.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::{fold_tail, folded_text, level_prefix, truncate};
    use crate::mandara::plugin::types::Tone;

    #[test]
    fn every_level_prefix_tones_its_line() {
        assert_eq!(level_prefix("✖ boom").tone, Tone::Error);
        assert_eq!(level_prefix("▲ caution").tone, Tone::Warning);
        assert_eq!(level_prefix("● done").tone, Tone::Success);
        assert_eq!(level_prefix("• halogen: info").tone, Tone::Normal);
        assert_eq!(level_prefix("   quiet").tone, Tone::Muted);
        assert_eq!(level_prefix("• halogen: info").text, "halogen: info");
    }

    #[test]
    fn a_long_line_ends_on_an_ellipsis() {
        assert_eq!(truncate("abcdef", 6), "abcdef");
        assert_eq!(truncate("abcdefg", 4), "abc…");
    }

    #[test]
    fn a_run_of_identical_lines_folds_into_one_entry_with_its_count() {
        let entries =
            fold_tail("• serve_api: dflash2\n• serve_api: dflash2\n• serve_api: dflash2\n● up");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "serve_api: dflash2");
        assert_eq!(entries[0].count, 3);
        assert_eq!(entries[0].tone, Tone::Normal);
        assert_eq!(entries[1].count, 1);
        assert_eq!(entries[1].tone, Tone::Success);
    }

    #[test]
    fn lines_that_differ_keep_their_own_tones_and_counts() {
        let entries = fold_tail("✖ boom\n▲ boom");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].tone, Tone::Error);
        assert_eq!(entries[1].tone, Tone::Warning);
        assert_eq!(folded_text(&entries[1], 50), "boom");
    }

    #[test]
    fn the_folded_line_carries_the_run_count() {
        let entries = fold_tail("• x\n• x");
        assert_eq!(folded_text(&entries[0], 50), "x ×2");
    }
}
