// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The arguments the tools take, one struct per tool.

use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The arguments the models tool takes: none.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct Nothing {}

/// The arguments of the image tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ImageRequest {
    /// What the picture shows. Write a visual prompt: the subject, the
    /// style, the composition — this goes to the image model as it is.
    pub prompt: String,
    /// The picture size as `WIDTHxHEIGHT`, from 256x256 to 1024x1024.
    /// Leave empty for the default.
    pub size:   Option<String>
}

/// The arguments of the speech tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SpeakRequest {
    /// The text to speak, up to about 4000 characters.
    pub text:  String,
    /// One of the nine preset voices: `aiden`, `dylan`, `eric`,
    /// `ono_anna`, `ryan`, `serena`, `sohee`, `uncle_fu`, `vivian`. The
    /// default is serena.
    pub voice: Option<String>
}

/// The arguments of the transcription tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct TranscribeRequest {
    /// The path of a WAV file on this machine, up to 20 minutes long.
    pub path:     String,
    /// The language of the recording, as a name or a two-letter code.
    /// Leave empty and the model detects it.
    pub language: Option<String>
}

/// The arguments of the embeddings tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct EmbedRequest {
    /// The texts to embed. A query that searches should carry the model's
    /// own `Instruct: <task>\nQuery: <text>` line; the texts that are
    /// searched should not.
    pub input: Vec<String>
}

/// The arguments of the rerank tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct RerankRequest {
    /// The query the documents are scored against.
    pub query:     String,
    /// The documents to score, as texts.
    pub documents: Vec<String>,
    /// How many of the best documents to return. The default returns all.
    pub top_n:     Option<u32>
}

/// The arguments of the decision tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct DecideRequest {
    /// The text the questions are about: a message, a passage, a review.
    pub state:     String,
    /// The questions in the System One shape: each carries a `type`
    /// (`choice`, `noul`, `score`), `instructions` naming the question, and
    /// `criteria` — for a `choice`, a map of option to description (2 to 10
    /// options); for a `score`, an ordered list of levels. The answer
    /// carries a probability for every option.
    pub questions: serde_json::Value
}

/// The arguments of the moderation tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ModerateRequest {
    /// The text to label.
    pub input: String
}

/// The arguments of the events tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct EventsRequest {
    /// How many of the newest journal lines to return. The default is 50,
    /// the limit is 500.
    pub tail:    Option<u32>,
    /// The least level to return: `info`, `warn` or `error`. Leave empty
    /// for every line.
    pub level:   Option<String>,
    /// Keep the lines of one `xenon <command>` run only, as the command
    /// names itself (`start`, `model`, `upgrade`).
    pub command: Option<String>
}

/// The arguments of the log tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct LogsRequest {
    /// How many of the newest lines to return. The default is 50, the
    /// limit is 500.
    pub tail:  Option<u32>,
    /// The least level to return: `info`, `warn` or `error` — every line
    /// from the chosen level up. Leave empty for the raw lines.
    pub level: Option<String>
}

/// The arguments of the documentation tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct DocsRequest {
    /// The page to read, as its file name (`api.md`, `NPU.md`, `FLAGS.md`).
    /// Leave empty to list the pages the base holds.
    pub page:  Option<String>,
    /// Search the pages for this text and return the matching passages,
    /// each kept whole with its heading, instead of reading a whole page.
    pub query: Option<String>
}

/// The arguments of the raw route tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct RouteRequest {
    /// The path of the route to call, as the API names it:
    /// `/v1/chat/completions`, `/v1/models`, `/v1/embeddings`,
    /// `/v1/moderations`, `/v1/audio/speech` — any route of the API.
    pub path: String,
    /// The JSON body of the request. With a body the call POSTs it;
    /// without one the call GETs the path. The body carries the `model`
    /// field, which names the model the route serves it with.
    pub body: Option<serde_json::Value>
}

/// The arguments of the config tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ConfigRequest {
    /// What to do with the settings: `list` to see every setting, `get` to
    /// read one, or `set` to change one.
    pub action: String,
    /// The setting the action works on, in any case, as it names itself in
    /// `list`. `get` and `set` require it.
    pub key:    Option<String>,
    /// The new value of the setting. `set` requires it; an empty value
    /// removes the setting from the file.
    pub value:  Option<String>
}
