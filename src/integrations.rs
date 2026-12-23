// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Integrations with the surrounding tools — Claude Code, `OpenCode`, and the
//! hook.

pub mod claude;
pub mod hook;
pub mod install;
pub mod opencode;
pub mod settings;
pub mod shell_env;

/// The stable model name every client configuration uses.
///
/// The server passes any name it does not know through to whichever checkpoint
/// it loaded, so one constant name keeps Claude Code and `OpenCode` working
/// across model switches — their settings never name a model the server
/// dropped, and a switch never rewrites them.
pub const CLIENT_MODEL_ALIAS: &str = "xenon-local";
