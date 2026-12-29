// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! CLI output — colors, message levels, and prompts.

mod checks;
mod colors;
pub(crate) mod dry_run;
mod json;
mod numbers;
mod progress;
mod prompt;
mod tables;
mod text;

pub use checks::have;
pub use colors::{ColorScheme, LABEL_WIDTH, init_colors, scheme};
pub use json::{
    CONFIG_LIST_FIELDS, ContextReport, MODEL_LIST_FIELDS, ModelDetail, UpdateRow, VersionFacts,
    config_context_document, config_get_document, config_list_document, doctor_document,
    find_document, model_detail_document, model_list_document, model_status_document,
    name_list_document, print_json_result, search_status_document, select_fields, system_document,
    unused_document, update_document, version_document
};
pub use numbers::{fmt_count, fmt_num};
pub use progress::Ticker;
pub use prompt::{ask, ask_number, ask_yes_no, can_ask, mask_secret, refuse_questions};
pub use tables::{header_cells, styled_table};
pub use text::{
    JOURNAL_TARGET, KIND_HINT, KIND_INFO, KIND_SUCCESS, KIND_WARN, MARKER_ERR, MARKER_OK,
    MARKER_WARN, ago_text, bold_field, field, field_w, heading, hint, hint_stderr, info, ok, warn,
    warn_line
};
