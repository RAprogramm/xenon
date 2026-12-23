// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The text the voice loop works with: the wake word and the thinking
//! trigger come off the task, the reasoning block and the marks come off
//! the reply, the stream folds into whole sentences, and the ring of the
//! assistant's own voice tells its echo from a person.

use std::{collections::VecDeque, mem::take, sync::Mutex};

/// The phrases a spoken request carries when it asks for reasoning.
const THINK_TRIGGERS: &[&str] = &["подумай", "думай", "поразмысли", "хорошенько"];

/// What the assistant says while it reasons; the turns rotate through
/// them, so the same phrase does not repeat every time.
const THINK_FILLERS: &[&str] = &[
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
const STOP_WORDS: &[&str] = &["stop", "exit", "quit", "стоп", "выход", "хватит", "пока"];

/// Whether the text asks the loop to stop, with or without a period.
#[must_use]
pub fn stop_word(text: &str) -> bool {
    let trimmed = text.trim().to_lowercase();
    let bare = trimmed.trim_end_matches('.');
    STOP_WORDS.contains(&bare)
}

/// How many of the assistant's own sentences stay in its memory, so a
/// tail of the reply heard after the playback still finds its words.
const OWN_VOICE_MEMORY: usize = 12;

/// The shortest heard phrase the own-voice gate considers: shorter turns
/// are too easy to mirror by chance to be judged on their words.
const MIN_ECHO_CHARS: usize = 8;

/// How close a heard phrase must read to a sentence the assistant said
/// for it to count as its own voice coming back.
const OWN_VOICE_MATCH: f64 = 0.6;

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
fn normalize_speech(text: &str) -> String {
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
fn wake_variants(wake_word: &str) -> Vec<String> {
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
fn is_wake_word(word: &str, wake_word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    wake_variants(wake_word).iter().any(|variant| {
        strsim::damerau_levenshtein(word, variant) * 2 <= variant.chars().count().clamp(3, 6)
    })
}

/// The word without the punctuation the ASR may attach.
fn word_clean(word: &str) -> String {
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
fn sentence_end(text: &str) -> Option<usize> {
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

/// The accumulating reply stream: holds the tail that is not whole yet,
/// drops the reasoning block, and hands out whole sentences.
#[derive(Default)]
pub struct ReplyFold {
    pending:  String,
    in_think: bool
}

impl ReplyFold {
    /// Fold one delta in, skipping whatever sits inside the reasoning
    /// block, so a thinking turn's thoughts never reach the speaker.
    pub fn push(&mut self, delta: &str) {
        let mut rest = delta;
        if self.in_think {
            if let Some(close) = rest.find("</think>") {
                self.in_think = false;
                rest = &rest[close + "</think>".len()..];
            } else {
                return;
            }
        }
        if let Some(open) = rest.find("<think>") {
            self.pending.push_str(&rest[..open]);
            self.in_think = true;
            return;
        }
        self.pending.push_str(rest);
    }

    /// The whole sentences at the head of the buffer, leaving the tail.
    #[must_use]
    pub fn take_sentences(&mut self) -> Vec<String> {
        let mut done = Vec::new();
        while let Some(cut) = sentence_end(&self.pending) {
            let head: String = self.pending.drain(..cut).collect();
            if !head.trim().is_empty() {
                done.push(head);
            }
        }
        done
    }

    /// What is left when the stream ends.
    #[must_use]
    pub fn finish(&mut self) -> String {
        take(&mut self.pending)
    }
}

/// The reply without the model's reasoning: the reader hears the answer,
/// not the thoughts that led to it.
#[must_use]
fn strip_think(reply: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn spoken() -> Vec<String> {
        vec![
            "Проверил связь, всё в порядке.".to_string(),
            "Отвечаю: сервер работает.".to_string(),
        ]
    }

    #[test]
    fn a_tail_of_a_recent_sentence_is_the_own_voice() {
        assert!(heard_is_own_voice(&spoken(), "всё в порядке"));
        assert!(heard_is_own_voice(&spoken(), "сервер работает"));
    }

    #[test]
    fn a_close_read_of_a_recent_sentence_is_the_own_voice() {
        assert!(heard_is_own_voice(
            &spoken(),
            "Проверил связь все в порядке!"
        ));
    }

    #[test]
    fn a_fresh_request_is_not_the_own_voice() {
        assert!(!heard_is_own_voice(&spoken(), "какая погода в москве"));
        assert!(!heard_is_own_voice(&spoken(), "открой терминал"));
    }

    #[test]
    fn a_short_fragment_is_never_judged_as_the_own_voice() {
        assert!(!heard_is_own_voice(&spoken(), "всё"));
        assert!(!heard_is_own_voice(&spoken(), "сервер"));
    }

    #[test]
    fn the_ring_keeps_only_the_recent_sentences() {
        let ring = Mutex::new(VecDeque::new());
        for i in 0..(OWN_VOICE_MEMORY + 5) {
            remember(&ring, &format!("фраза номер {i}"));
        }
        let kept: Vec<String> = {
            let ring = ring.lock().expect("the ring is not poisoned");
            ring.iter().cloned().collect()
        };
        assert_eq!(kept.len(), OWN_VOICE_MEMORY);
        assert!(!kept.iter().any(|said| said.ends_with("номер 0")));
        assert!(
            kept.iter()
                .any(|said| said.ends_with(&format!("номер {}", OWN_VOICE_MEMORY + 4)))
        );
    }

    #[test]
    fn normalization_folds_case_and_punctuation() {
        assert_eq!(normalize_speech("Привет,  мир!"), "привет мир");
    }

    #[test]
    fn the_wake_word_strips_off_the_task() {
        assert_eq!(
            strip_wake_word("Ксенон, кто ты?", "xenon").as_deref(),
            Some("кто ты?")
        );
        assert_eq!(
            strip_wake_word("Xenon status", "xenon").as_deref(),
            Some("status")
        );
        assert_eq!(strip_wake_word("ксенон", "xenon").as_deref(), Some(""));
    }

    #[test]
    fn the_asr_mangling_of_the_wake_still_matches() {
        assert_eq!(
            strip_wake_word("К сынонг, кто ты?", "xenon").as_deref(),
            Some("кто ты?")
        );
        assert_eq!(strip_wake_word("ксенонг", "xenon").as_deref(), Some(""));
        assert_eq!(
            strip_wake_word("ksenon, какая погода", "xenon").as_deref(),
            Some("какая погода")
        );
    }

    #[test]
    fn a_phrase_that_does_not_address_the_daemon_is_ignored() {
        assert!(strip_wake_word("привет как дела", "xenon").is_none());
        assert!(strip_wake_word("какая погода в москве", "xenon").is_none());
        assert!(strip_wake_word("", "xenon").is_none());
        assert!(strip_wake_word("стоп", "xenon").is_none());
    }

    #[test]
    fn a_custom_wake_word_matches_itself_only() {
        assert_eq!(
            strip_wake_word("alexa, what time is it", "alexa").as_deref(),
            Some("what time is it")
        );
        assert!(strip_wake_word("К сынонг, кто ты?", "alexa").is_none());
    }

    #[test]
    fn the_thinking_trigger_comes_off_the_task() {
        let (task, forced) = extract_thinking("Подумай, сколько будет дважды два");
        assert_eq!(task, "сколько будет дважды два");
        assert!(forced);
    }

    #[test]
    fn a_bare_trigger_stays_a_normal_question() {
        let (task, forced) = extract_thinking("думай");
        assert_eq!(task, "думай");
        assert!(!forced);
        let (task, forced) = extract_thinking("какая погода");
        assert_eq!(task, "какая погода");
        assert!(!forced);
    }

    #[test]
    fn speech_text_drops_the_reasoning_block() {
        assert_eq!(
            speech_text(
                "<think>дважды два — четыре, потому что два умножить на два</think>\n\nДважды два — четыре."
            ),
            "Дважды два — четыре."
        );
    }

    #[test]
    fn the_fillers_rotate_over_the_turns() {
        assert_ne!(filler(0), filler(1));
        assert_eq!(filler(3), filler(0));
    }

    #[test]
    fn speech_text_drops_code_and_marks() {
        let reply =
            "# Title\nLook at `xenon start`:\n```bash\nxenon start\n```\nIt **runs** _now_.";
        assert_eq!(
            speech_text(reply),
            "Title Look at xenon start: It runs now."
        );
    }

    #[test]
    fn a_stop_word_ends_the_loop_with_or_without_a_period() {
        assert!(stop_word("Стоп"));
        assert!(stop_word("stop."));
        assert!(!stop_word("stop talking"));
        assert!(!stop_word("What is the weather"));
    }

    #[test]
    fn a_chat_delta_comes_off_the_stream_line() {
        let line = r#"data: {"choices":[{"delta":{"content":"привет"}}]}"#;
        assert_eq!(chat_delta(line).as_deref(), Some("привет"));
        assert_eq!(chat_delta("data: [DONE]").as_deref(), Some(""));
        assert_eq!(chat_delta(": keep-alive"), None);
        assert_eq!(chat_delta("event: done"), None);
    }

    #[test]
    fn a_sentence_ends_at_the_mark_and_not_inside_a_number() {
        assert_eq!(sentence_end("Первое. Второе"), Some("Первое.".len()));
        assert_eq!(sentence_end("Стоит 3.14 рублей"), None);
        assert_eq!(sentence_end("Точка в конце."), Some(25));
        assert_eq!(sentence_end("без конца"), None);
    }

    #[test]
    fn the_fold_hands_out_whole_sentences_and_keeps_the_tail() {
        let mut fold = ReplyFold::default();
        fold.push("Первое предложе");
        assert_eq!(fold.take_sentences(), Vec::<String>::new());
        fold.push("ние. Второе");
        let done = fold.take_sentences();
        assert_eq!(done, vec!["Первое предложение."]);
        assert_eq!(fold.finish(), " Второе");
    }

    #[test]
    fn the_fold_drops_the_reasoning_block() {
        let mut fold = ReplyFold::default();
        fold.push("<think>размышл");
        fold.push("яю, два два четыре</think> Ответ готов.");
        let done = fold.take_sentences();
        assert_eq!(done, vec![" Ответ готов."]);
    }
}
