// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The page regions the command center composes: top bar, hardware column,
//! model panel, specialists, and the right column.

use gpui::{Pixels, px};

pub mod hardware;
pub mod topbar;

/// The window width under which the top bar drops its secondary facts.
pub const COMPACT_WIDTH: Pixels = px(1280.0);

/// The window height under which the panels tighten their vertical
/// rhythm: smaller gaps, tighter card padding, shorter sparklines.
pub const COMPACT_HEIGHT: Pixels = px(900.0);

/// The two compact modes the layout reads from the window size: the
/// width mode drops secondary facts, the height mode tightens spacing.
#[must_use]
pub fn compact_modes(width: Pixels, height: Pixels) -> (bool, bool) {
    (width < COMPACT_WIDTH, height < COMPACT_HEIGHT)
}

#[cfg(test)]
mod tests {
    use gpui::px;

    use super::compact_modes;

    #[test]
    fn the_compact_modes_follow_the_window_size() {
        assert_eq!(compact_modes(px(1440.0), px(1024.0)), (false, false));
        assert_eq!(compact_modes(px(942.0), px(1024.0)), (true, false));
        assert_eq!(compact_modes(px(1440.0), px(700.0)), (false, true));
        assert_eq!(compact_modes(px(900.0), px(600.0)), (true, true));
    }
}
