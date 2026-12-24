// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Voice and research config fields — the wake word and the learn steps.

use crate::config::{
    Config,
    fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
};

config_group! {
    VoiceFields {
        "WAKE_WORD" : string => wake_word,
        "VOICE" : string => voice,
        "VOICE_INPUT_DEVICE" : string => voice_input_device,
        "VOICE_OUTPUT_DEVICE" : string => voice_output_device,
        "ASR_LANGUAGE" : string => asr_language,
        "FOLLOW_UP_SECS" : u64 => follow_up_secs,
        "VOICE_SLEEP_SECS" : u64 => voice_sleep_secs,
        "VOICE_SILENCE_MS" : u64 => voice_silence_ms,
        "VOICE_MIN_RECORD_MS" : u64 => voice_min_record_ms,
        "BARGE_IN" : bool => barge_in,
        "BARGE_DELAY_MS" : u64 => barge_delay_ms,
        "LEARN_UPSTREAM" : bool => learn_upstream,
        "LEARN_ANALYST" : string => learn_analyst,
    }
}
