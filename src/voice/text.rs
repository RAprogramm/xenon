// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The text the voice loop works with: the wake word and the thinking
//! trigger come off the task, the reasoning block and the marks come off
//! the reply, the stream folds into whole sentences, and the ring of the
//! assistant's own voice tells its echo from a person.

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, sync::Mutex};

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

mod reply_fold;
mod speech;

pub use reply_fold::ReplyFold;
#[cfg(test)]
use speech::OWN_VOICE_MEMORY;
#[cfg(test)]
use speech::normalize_speech;
#[cfg(test)]
use speech::sentence_end;
pub use speech::{
    chat_delta, extract_thinking, filler, heard_is_own_voice, remember, speech_text, stop_word,
    strip_wake_word
};
