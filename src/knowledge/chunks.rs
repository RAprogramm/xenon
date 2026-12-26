// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The text splitter of the knowledge base.
//!
//! A page is markdown prose: headings bound sections, paragraphs carry the
//! sense. `split` cuts a page into chunks that keep each passage whole —
//! a chunk carries the heading it belongs to, so a returned passage keeps
//! its context. Oversized lines are hard-split at a boundary, so no chunk
//! ever exceeds the cap and no character of the page is lost.

/// The target size of one chunk, in characters. A chunk flushes once the
/// next paragraph would push the accumulated text past this mark.
pub const TARGET_SIZE: usize = 1200;

/// The hard cap of one chunk, in characters. No chunk ever grows past it:
/// an oversized line is split at a boundary before it accumulates.
pub const HARD_CAP: usize = 4000;

/// How many chunks one page contributes to a search result, so a single
/// page cannot flood the answer.
pub const MAX_CHUNKS_PER_PAGE: usize = 3;

/// One passage of a page, kept whole for the search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// The text of the passage, trimmed and with the heading it belongs to.
    pub text: String
}

/// Split a page into chunks a search can return whole.
///
/// A line starting with `#` opens a new chunk and the chunk carries its own
/// heading. Paragraphs accumulate until the next one would exceed
/// [`TARGET_SIZE`], then the chunk flushes. A single oversized line is
/// hard-split at the [`HARD_CAP`] on a whitespace boundary. Every character
/// of the input appears in exactly one chunk; whitespace at the boundaries
/// is normalized away.
#[must_use]
pub fn split(text: &str) -> Vec<Chunk> {
    let mut chunks = Vec::new();
    let mut buffer = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            flush(&mut buffer, &mut chunks);
        }
        if !buffer.is_empty() && buffer.chars().count() + trimmed.chars().count() > TARGET_SIZE {
            flush(&mut buffer, &mut chunks);
        }
        for piece in hard_split(trimmed, HARD_CAP) {
            if !buffer.is_empty() && buffer.chars().count() + 1 + piece.chars().count() > HARD_CAP
            {
                flush(&mut buffer, &mut chunks);
            }
            if !buffer.is_empty() {
                buffer.push('\n');
            }
            buffer.push_str(&piece);
            if buffer.chars().count() > TARGET_SIZE {
                flush(&mut buffer, &mut chunks);
            }
        }
    }
    flush(&mut buffer, &mut chunks);
    chunks
}

/// The chunks of a page that carry the needle, matched case-insensitively,
/// up to `limit` of them — whole passages, never fragments.
#[must_use]
pub fn select(text: &str, needle: &str, limit: usize) -> Vec<Chunk> {
    let needle = needle.to_lowercase();
    split(text)
        .into_iter()
        .filter(|chunk| chunk.text.to_lowercase().contains(&needle))
        .take(limit)
        .collect()
}

/// Move the accumulated buffer into the chunks as one passage, if any.
fn flush(buffer: &mut String, chunks: &mut Vec<Chunk>) {
    let text = buffer.trim();
    if !text.is_empty() {
        chunks.push(Chunk {
            text: text.to_owned()
        });
    }
    buffer.clear();
}

/// Cut one oversized line into pieces of at most `cap` characters, each
/// piece ending on a whitespace boundary when one exists in the window.
/// The pieces keep the input order and lose no character.
fn hard_split(text: &str, cap: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut rest = text.chars().collect::<Vec<char>>();
    while rest.len() > cap {
        let (window, tail) = rest.split_at(cap);
        let cut = window
            .iter()
            .rposition(|ch| ch.is_whitespace())
            .map_or(cap, |index| index + 1);
        let (piece, continued) = window.split_at(cut);
        let piece = piece.iter().collect::<String>();
        let piece = piece.trim_end();
        if !piece.is_empty() {
            pieces.push(piece.to_owned());
        }
        let mut next = continued.to_vec();
        next.extend_from_slice(tail);
        rest = next;
    }
    if !rest.is_empty() {
        pieces.push(rest.iter().collect::<String>());
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with every whitespace run collapsed to one space, so the
    /// comparison ignores the boundary normalization of the splitter.
    fn normalized(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// A page of small sections: heading, two short paragraphs, blank line.
    fn small_section(index: usize) -> String {
        format!(
            "# Section {index}\n\nThe first paragraph of section {index} carries the \
             plain prose of the page, short enough to stay whole.\n\nThe second \
             paragraph adds a little more text about section {index}, still well \
             under the target size of a chunk.\n"
        )
    }

    /// Assert that the chunks, joined and whitespace-normalized, reproduce
    /// the normalized page: the splitter dropped no character.
    fn assert_keeps_every_character(page: &str, chunks: &[Chunk]) {
        assert_eq!(
            normalized(
                &chunks
                    .iter()
                    .map(|chunk| chunk.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            normalized(page)
        );
    }

    #[test]
    fn split_keeps_small_sections_whole_under_their_heading() {
        let page = (0..20).map(small_section).collect::<String>();
        let chunks = split(&page);
        assert!(chunks.len() >= 20);
        for chunk in &chunks {
            assert!(chunk.text.chars().count() <= HARD_CAP);
            assert!(chunk.text.starts_with('#'));
        }
        assert_keeps_every_character(&page, &chunks);
    }

    #[test]
    fn split_hard_splits_an_oversized_paragraph_at_the_cap() {
        let paragraph = "x".repeat(3500) + &" word ".repeat(3000);
        let page = format!("# Huge\n\n{paragraph}\n\n# Next\n\nShort tail paragraph.\n");
        let chunks = split(&page);
        assert!(chunks.len() >= 4);
        for chunk in &chunks {
            assert!(chunk.text.chars().count() <= HARD_CAP);
            assert_ne!(chunk.text, "");
        }
        assert_keeps_every_character(&page, &chunks);
    }

    #[test]
    fn a_short_word_before_an_oversized_token_never_exceeds_the_cap() {
        let page = format!("See {}\n", "x".repeat(4900));
        let chunks = split(&page);
        for chunk in &chunks {
            assert!(chunk.text.chars().count() <= HARD_CAP);
        }
        let squeeze = |text: &str| {
            text.chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
        };
        let joined = chunks
            .iter()
            .map(|chunk| chunk.text.as_str())
            .collect::<String>();
        assert_eq!(squeeze(&joined), squeeze(&page));
    }

    #[test]
    fn split_never_drops_a_single_character() {
        let page = "Intro line.\n\n".to_owned()
            + &"word ".repeat(5000)
            + "\n\n# Heading\n\nBody.\n\n\t  spaces at the boundary  \n\nEnd.\n";
        let chunks = split(&page);
        assert_keeps_every_character(&page, &chunks);
    }

    #[test]
    fn select_returns_whole_matching_chunks_up_to_the_cap() {
        let page = (0..6).map(small_section).collect::<String>();
        let chunks = select(&page, "paragraph", MAX_CHUNKS_PER_PAGE);
        assert_eq!(chunks.len(), 3);
        assert!(chunks[0].text.contains("The first paragraph of section 0"));
        assert!(
            chunks[0]
                .text
                .contains("The second paragraph adds a little more")
        );
        assert!(chunks.iter().all(|chunk| chunk.text.starts_with('#')));
        for chunk in &chunks {
            assert!(chunk.text.to_lowercase().contains("paragraph"));
        }
    }

    #[test]
    fn select_matches_case_insensitively_and_stops_at_the_limit() {
        let page = (0..6).map(small_section).collect::<String>();
        let chunks = select(&page, "SECTION 1", MAX_CHUNKS_PER_PAGE);
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].text.starts_with("# Section 1"));
        let all = select(&page, "paragraph", usize::MAX);
        assert_eq!(all.len(), 6);
    }

    #[test]
    fn select_returns_nothing_when_no_chunk_matches() {
        let page = small_section(1);
        assert_eq!(select(&page, "quantum flux", 3).len(), 0);
    }
}
