// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The text of the spoken exchange: the wake word, the thinking trigger,
//! the echo of the assistant's own voice, and the marks of the reply.

use std::{collections::VecDeque, sync::Mutex};

/// The phrases a spoken request carries when it asks for reasoning.
pub const THINK_TRIGGERS: &[&str] = &["подумай", "думай", "поразмысли", "хорошенько"];

/// What the assistant says while it reasons; the turns rotate through
/// them, so the same phrase does not repeat every time.
pub const THINK_FILLERS: &[&str] = &[
    "Дай подумаю.",
    "Секунду, сейчас подумаю.",
    "Сейчас прикину."
];

/// The filler for one thinking turn, rotating over the session's turns.
#[must_use]
pub fn filler(turns: usize) -> &'static str {
    THINK_FILLERS
        .get(turns % THINK_FILLERS.len())
        .copied()
        .unwrap_or("Дай подумаю.")
}

/// Split a spoken request into the clean task and the thinking flag.
///
/// The trigger words ask for reasoning and come off the task; a request
/// that is only the trigger stays whole and answers as a normal question.
#[must_use]
pub fn extract_thinking(heard: &str) -> (String, bool) {
    let lower = heard.to_lowercase();
    if !THINK_TRIGGERS.iter().any(|trigger| lower.contains(trigger)) {
        return (heard.to_string(), false);
    }
    let cleaned: Vec<&str> = heard
        .split_whitespace()
        .filter(|word| {
            let lower = word.to_lowercase();
            !THINK_TRIGGERS.iter().any(|trigger| lower.contains(trigger))
        })
        .collect();
    let cleaned = cleaned.join(" ");
    if cleaned.is_empty() {
        (heard.to_string(), false)
    } else {
        (cleaned, true)
    }
}

/// The words that end the talk loop, spoken or typed.
pub const STOP_WORDS: &[&str] = &["stop", "exit", "quit", "стоп", "выход", "хватит", "пока"];

/// Whether the text asks the loop to stop, with or without a period.
#[must_use]
pub fn stop_word(text: &str) -> bool {
    let trimmed = text.trim().to_lowercase();
    let bare = trimmed.trim_end_matches('.');
    STOP_WORDS.contains(&bare)
}

/// How many of the assistant's own sentences stay in its memory, so a
/// tail of the reply heard after the playback still finds its words.
pub const OWN_VOICE_MEMORY: usize = 12;

/// The shortest heard phrase the own-voice gate considers: shorter turns
/// are too easy to mirror by chance to be judged on their words.
pub const MIN_ECHO_CHARS: usize = 8;

/// How close a heard phrase must read to a sentence the assistant said
/// for it to count as its own voice coming back.
pub const OWN_VOICE_MATCH: f64 = 0.6;

/// Keep one sentence the assistant just said in the ring of its own voice.
pub fn remember(own_voice: &Mutex<VecDeque<String>>, said: &str) {
    if let Ok(mut recent) = own_voice.lock() {
        recent.push_back(said.to_string());
        while recent.len() > OWN_VOICE_MEMORY {
            recent.pop_front();
        }
    }
}

/// Whether the heard phrase is one of the assistant's own sentences
/// coming back through the microphone.
///
/// The echo canceller subtracts the reply while it plays, but a tail
/// that rings after the playback can still reach the transcription. The
/// ring of recent sentences is the second gate: a heard phrase that
/// mirrors one — whole, a fragment of it, or a close read of it — is
/// the assistant's voice, and the turn is dropped.
#[must_use]
pub fn heard_is_own_voice(spoken: &[String], heard: &str) -> bool {
    let heard = normalize_speech(heard);
    if heard.chars().count() < MIN_ECHO_CHARS {
        return false;
    }
    spoken.iter().any(|said| {
        let said = normalize_speech(said);
        let mirrored = said.chars().count() >= MIN_ECHO_CHARS
            && (said.contains(&heard) || heard.contains(&said));
        mirrored || strsim::normalized_damerau_levenshtein(&said, &heard) >= OWN_VOICE_MATCH
    })
}

/// The words of a phrase with case and punctuation folded away, so an
/// echo of a sentence and the sentence itself read the same.
pub fn normalize_speech(text: &str) -> String {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Strip the wake word off the start of a phrase; `None` when the phrase
/// does not address the daemon.
#[must_use]
pub fn strip_wake_word(heard: &str, wake_word: &str) -> Option<String> {
    let trimmed = heard.trim();
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    let first = word_clean(words.first().copied().unwrap_or_default());
    if !is_wake_word(&first, wake_word) {
        let joined = format!(
            "{first}{}",
            word_clean(words.get(1).copied().unwrap_or_default())
        );
        if !joined.is_empty() && is_wake_word(&joined, wake_word) {
            return Some(words[2..].join(" "));
        }
        return None;
    }
    Some(words[1..].join(" "))
}

/// The spellings the ASR may write for the wake word: the configured one
/// and, for the machine's own name, its Cyrillic and Latin forms.
pub fn wake_variants(wake_word: &str) -> Vec<String> {
    match wake_word {
        "xenon" | "ксенон" | "ksenon" => [
            "xenon",
            "ксенон",
            "ksenon",
            "зенон",
            "zenon",
            "зен",
            "zen",
            "зено",
            "zeno"
        ]
        .map(String::from)
        .into_iter()
        .collect(),
        other => vec![other.to_string()]
    }
}

/// Whether a spoken word is the wake word, close enough for the ASR.
///
/// The distance the ASR may add grows with the word: half its length,
/// never more than three. The Damerau-Levenshtein distance counts a
/// transposition as one, so a slurred «ксено» or a swapped pair still
/// meets its word.
pub fn is_wake_word(word: &str, wake_word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    wake_variants(wake_word).iter().any(|variant| {
        strsim::damerau_levenshtein(word, variant) * 2 <= variant.chars().count().clamp(3, 6)
    })
}

/// The word without the punctuation the ASR may attach.
pub fn word_clean(word: &str) -> String {
    word.trim_matches(['.', ',', '!', '?', '"', '«', '»', ':', ';'])
        .to_lowercase()
}

/// Strip what a speaker should not read: fenced code, inline markdown,
/// headings, and the empty lines around them.
#[must_use]
pub fn speech_text(reply: &str) -> String {
    let reply = strip_think(reply);
    let mut plain = String::with_capacity(reply.len());
    let mut in_fence = false;
    for line in reply.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            plain.push_str(line);
            plain.push('\n');
        }
    }
    plain
        .chars()
        .filter(|character| !matches!(character, '*' | '_' | '`' | '#' | '>'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The text one chat stream line carries: the first choice's content
/// delta, `None` for any line that is not a data event.
#[must_use]
pub fn chat_delta(line: &str) -> Option<String> {
    let rest = line.strip_prefix("data:")?.trim();
    if rest == "[DONE]" {
        return Some(String::new());
    }
    let value: serde_json::Value = serde_json::from_str(rest).ok()?;
    value
        .pointer("/choices/0/delta/content")
        .and_then(serde_json::Value::as_str)
        .map(String::from)
}

/// The offset just past the first whole sentence in `text`: `.` `!` and
/// `?` end one when the end of the text or a space follows, so a decimal
/// point inside a number never cuts.
pub fn sentence_end(text: &str) -> Option<usize> {
    for (index, mark) in text.char_indices() {
        if !matches!(mark, '.' | '!' | '?') {
            continue;
        }
        let after = index + mark.len_utf8();
        if text[after..].chars().next().is_none_or(char::is_whitespace) {
            return Some(after);
        }
    }
    None
}

/// The reply without the model's reasoning: the reader hears the answer,
/// not the thoughts that led to it.
#[must_use]
pub fn strip_think(reply: &str) -> String {
    let lower = reply.to_lowercase();
    let Some(open) = lower.find("<think>") else {
        return reply.to_string();
    };
    let tail = &reply[open..];
    tail.to_lowercase().find("</think>").map_or_else(
        || reply[..open].to_string(),
        |close| {
            let after = &tail[close + "</think>".len()..];
            format!("{}{}", &reply[..open], after.trim_start())
        }
    )
}
