// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The accumulating reply stream: the tail that is not a whole sentence
//! yet, and the reasoning block it drops.

use std::mem::take;

use super::speech::sentence_end;

/// The accumulating reply stream: holds the tail that is not whole yet,
/// drops the reasoning block, and hands out whole sentences.
#[derive(Default)]
pub struct ReplyFold {
    pub pending:  String,
    pub in_think: bool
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
