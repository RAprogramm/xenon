// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The near-miss match: the name a failure most likely meant.

use std::mem::swap;

/// The largest edit distance a name may be and still count as a near miss.
const MAX_DISTANCE: usize = 4;

/// The words of a message that could name a model or a setting.
///
/// A message carries its own story around the name, so the matcher reads the
/// words out of it and scores each one instead of asking the caller for the
/// name it typed.
#[must_use]
pub fn tokens(text: &str) -> Vec<String> {
    text.split(|character: char| {
        !character.is_ascii_alphanumeric() && !matches!(character, '.' | '-' | '_')
    })
    .map(|token| token.trim_matches(['.', '-']))
    .filter(|token| token.chars().count() >= 3)
    .map(str::to_ascii_lowercase)
    .collect()
}

/// The candidate closest to any word of a message.
///
/// The name a failure is about sits inside a sentence the error already
/// built, so every word is scored and the closest one wins.
#[must_use]
pub fn closest_word<'a>(text: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let mut best: Option<(usize, &str)> = None;
    for token in tokens(text) {
        let Some((distance, candidate)) = nearest(&token, candidates) else {
            continue;
        };
        if best.is_none_or(|(held, _)| distance < held) {
            best = Some((distance, candidate));
        }
    }
    best.map(|(_, candidate)| candidate)
}

/// The closest candidate and the distance to it, within the tolerance.
fn nearest<'a>(input: &str, candidates: &[&'a str]) -> Option<(usize, &'a str)> {
    let wanted = input.to_ascii_lowercase();
    let allowed = allowed_distance(wanted.chars().count());
    let mut best: Option<(usize, &str)> = None;
    for candidate in candidates {
        let distance = distance(&wanted, &candidate.to_ascii_lowercase());
        if distance > allowed {
            continue;
        }
        if best.is_none_or(|(held, _)| distance < held) {
            best = Some((distance, candidate));
        }
    }
    best
}

/// The edit distance a name of this length may miss by.
///
/// A short name has to be near-exact — `qwen` must not match `flint` — while
/// a long one may miss by a few letters.
const fn allowed_distance(length: usize) -> usize {
    let third = length / 3;
    if third < 1 {
        1
    } else if third > MAX_DISTANCE {
        MAX_DISTANCE
    } else {
        third
    }
}

/// The Levenshtein distance between two names.
fn distance(wanted: &str, held: &str) -> usize {
    let held: Vec<char> = held.chars().collect();
    let mut previous: Vec<usize> = (0..=held.len()).collect();
    let mut current = vec![0usize; held.len() + 1];
    for (index, wanted_char) in wanted.chars().enumerate() {
        current[0] = index + 1;
        for (column, held_char) in held.iter().enumerate() {
            let substitution = previous[column] + usize::from(wanted_char != *held_char);
            let deletion = previous[column + 1] + 1;
            let insertion = current[column] + 1;
            current[column + 1] = substitution.min(deletion).min(insertion);
        }
        swap(&mut previous, &mut current);
    }
    previous[held.len()]
}

#[cfg(test)]
mod tests {
    use super::{closest_word, distance, tokens};

    /// The stock model names the matcher suggests from.
    const MODELS: &[&str] = &["qwen3.8", "inkling", "flint", "qwen27b", "qwen4-35b"];

    #[test]
    fn a_misspelled_name_finds_the_model_it_meant() {
        assert_eq!(closest_word("qwen4-35", MODELS), Some("qwen4-35b"));
        assert_eq!(closest_word("qwen27", MODELS), Some("qwen27b"));
        assert_eq!(closest_word("inklng", MODELS), Some("inkling"));
    }

    #[test]
    fn a_name_no_model_is_close_to_stays_unmatched() {
        assert_eq!(closest_word("zzzzzzzz", MODELS), None);
        assert_eq!(closest_word("qwen", MODELS), None);
    }

    #[test]
    fn the_name_inside_a_sentence_is_the_one_suggested() {
        let message = "model not found: qwen4-35 — xenon model list shows the models";
        assert_eq!(closest_word(message, MODELS), Some("qwen4-35b"));
        assert_eq!(closest_word("nothing here is a model", MODELS), None);
    }

    #[test]
    fn a_setting_key_keeps_its_underscores() {
        let keys = ["PORT", "BIND_HOST", "HALOGEN_CTX"];
        assert_eq!(closest_word("HALOGEN_CTXX", &keys), Some("HALOGEN_CTX"));
        assert_eq!(closest_word("PORTT", &keys), Some("PORT"));
        assert_eq!(closest_word("BINDHOST", &keys), Some("BIND_HOST"));
    }

    #[test]
    fn the_distance_counts_the_edits_a_name_misses() {
        assert_eq!(distance("qwen4-35", "qwen4-35b"), 1);
        assert_eq!(distance("port", "port"), 0);
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(distance("qwen", "inkling"), 6);
    }

    #[test]
    fn the_words_of_a_message_keep_the_name_inside() {
        let words = tokens("`PORTT` names no setting. The keys: `xenon config list`");
        assert!(words.contains(&String::from("portt")), "{words:?}");
        assert!(words.contains(&String::from("setting")), "{words:?}");
    }
}
