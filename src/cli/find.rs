// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The command search: which command a word means.
//!
//! `xenon search` is the web search service; this is the search over the
//! commands themselves. The word is matched against the name of every command,
//! against the aliases it answers to, and against the one line of purpose the
//! help prints beside it. A word no command carries exactly falls back to the
//! near miss the advice layer already uses for a model name and a setting
//! key, so a misspelling still answers.
//!
//! Every command comes from the same tree the schema is built from, so the
//! search cannot name a command the binary does not run.

use std::iter::once;

use crate::{advice::near, cli::schema};

/// The rank a match earns; the lower, the closer the command sits to the word.
const EXACT: u8 = 0;
/// The word sits inside the name or an alias.
const PART: u8 = 1;
/// The word sits inside the purpose the help prints.
const PURPOSE: u8 = 2;
/// The word is one misspelling from a name.
const NEAR: u8 = 3;

/// One command the search found, and what the word matched on.
#[derive(Debug, Clone)]
pub struct Hit {
    /// The path of the command under the binary: `model list`.
    pub path:        String,
    /// The one line of purpose the help prints beside the command.
    pub about:       String,
    /// The group the root help lists the command under.
    pub group:       Option<String>,
    /// The alternative names the command answers to.
    pub aliases:     Vec<String>,
    /// Whether the command deletes files, or stops something that runs.
    pub destructive: bool,
    /// What the word matched: the name, an alias, the purpose, or a near miss.
    pub matched:     &'static str
}

/// Every command the word matches, the closest first.
///
/// # Arguments
///
/// * `word` — the word to look for; an empty word matches nothing.
///
/// # Returns
///
/// One hit per command the word reaches, best match first.
#[must_use]
pub fn search(word: &str) -> Vec<Hit> {
    let needle = word.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let entries = schema::entries();
    let mut found: Vec<(u8, Hit)> = entries
        .iter()
        .filter_map(|entry| {
            rank(entry, &needle).map(|(rank, matched)| (rank, hit(entry, matched)))
        })
        .collect();
    found.sort_by(|left, right| {
        rank_of(left)
            .cmp(&rank_of(right))
            .then_with(|| left.1.path.cmp(&right.1.path))
    });
    found.into_iter().map(|(_, entry)| entry).collect()
}

/// The order two hits are compared in: the rank first, then how deep the
/// command sits, so a command answers before the subcommand of the same name.
fn rank_of(hit: &(u8, Hit)) -> (u8, usize) {
    (hit.0, hit.1.path.split(' ').count())
}

/// The rank and the reason one command matches the word, when it does.
///
/// A name wins over an alias, an alias over a purpose, and a purpose over a
/// near miss, so the command the reader meant comes first.
fn rank(entry: &schema::Entry, needle: &str) -> Option<(u8, &'static str)> {
    let name = entry.name.to_ascii_lowercase();
    if name == needle {
        return Some((EXACT, "name"));
    }
    if name.contains(needle) {
        return Some((PART, "name"));
    }
    if hits_alias(&entry.aliases, needle) {
        return Some((PART, "alias"));
    }
    if entry.about.to_ascii_lowercase().contains(needle) {
        return Some((PURPOSE, "purpose"));
    }
    near_miss(entry, needle).then_some((NEAR, "near miss"))
}

/// Whether the word sits inside one of the aliases of a command.
fn hits_alias(aliases: &[String], needle: &str) -> bool {
    aliases
        .iter()
        .any(|alias| alias.to_ascii_lowercase().contains(needle))
}

/// Whether the word is one misspelling from the name or an alias.
///
/// The matcher is the one the advice layer runs on a model name and a setting
/// key, so a command name misses by the same amount a model name may.
fn near_miss(entry: &schema::Entry, needle: &str) -> bool {
    once(&entry.name)
        .chain(entry.aliases.iter())
        .any(|name| near::closest_word(needle, &[name.as_str()]).is_some())
}

/// The hit one command becomes.
fn hit(entry: &schema::Entry, matched: &'static str) -> Hit {
    Hit {
        path: entry.path.clone(),
        about: entry.about.clone(),
        group: entry.group.map(str::to_string),
        aliases: entry.aliases.clone(),
        destructive: entry.destructive,
        matched
    }
}

#[cfg(test)]
mod tests {
    use super::search;

    /// The paths of the hits, in the order they come back.
    fn paths(word: &str) -> Vec<String> {
        search(word).into_iter().map(|hit| hit.path).collect()
    }

    #[test]
    fn a_command_name_answers_on_its_own_name() {
        let found = paths("status");
        assert_eq!(found.first().map(String::as_str), Some("status"));
        assert!(found.contains(&String::from("model status")));
    }

    #[test]
    fn the_exact_name_comes_before_the_commands_that_hold_it() {
        let found = paths("model");
        assert_eq!(found.first().map(String::as_str), Some("model"));
        assert!(found.contains(&String::from("model list")));
    }

    #[test]
    fn an_alias_finds_the_command_it_names() {
        assert!(paths("ls").contains(&String::from("model list")));
        assert!(paths("rm").contains(&String::from("model remove")));
    }

    #[test]
    fn a_word_from_a_purpose_finds_the_command_it_describes() {
        assert!(paths("context").contains(&String::from("model detail")));
    }

    #[test]
    fn a_misspelling_still_answers_through_the_near_miss() {
        let found = search("uninstall");
        assert!(!found.is_empty(), "the near miss answers");
        assert!(found.iter().all(|hit| hit.matched == "near miss"));
    }

    #[test]
    fn a_word_no_command_carries_finds_nothing() {
        let unknown = paths("zzzzqqqq");
        assert!(unknown.is_empty(), "{unknown:?}");
        let blank = paths("");
        assert!(blank.is_empty(), "{blank:?}");
    }

    #[test]
    fn a_hit_carries_the_group_the_help_lists() {
        let found = search("status");
        assert_eq!(
            found.first().and_then(|hit| hit.group.as_deref()),
            Some("Server")
        );
    }
}
