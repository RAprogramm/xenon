// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The right column: the updates panel, the API endpoint rows, and the
//! journal.

use gpui::{IntoElement, ParentElement, ScrollHandle, Styled, div};

use crate::{
    app::{UiHook, UiState},
    snapshot::Snapshot,
    views::Scale
};

pub mod endpoints;
pub mod journal;
pub mod updates;

/// The right column: updates on top, the endpoint rows in the middle,
/// and the journal filling the rest.
#[must_use]
pub fn side_column(
    s: &Snapshot,
    ui: &UiState,
    hook: &UiHook,
    journal: &ScrollHandle,
    sc: Scale
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(sc.px(f32::from(crate::theme::COLUMN_GAP)))
        .child(updates::updates_panel(s, ui, hook, sc))
        .child(endpoints::api_panel(s, sc))
        .child(journal::journal_panel(s, journal, sc))
}
