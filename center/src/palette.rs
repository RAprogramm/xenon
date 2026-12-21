// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The desktop colors palette the Mandara shell writes for the apps
//! that draw their own controls, the format Skwir reads as well.

use std::{env::var_os, fs::read};

use gpui::Rgba;

/// The thirteen roles of one look, in the file's own order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesktopColors {
    /// The page ground behind every panel.
    pub background:     Rgba,
    /// The panel and chrome ground.
    pub chrome:         Rgba,
    /// The sidebar ground.
    pub sidebar:        Rgba,
    /// Body text on the grounds.
    pub text:           Rgba,
    /// Secondary text, hints and labels.
    pub text_muted:     Rgba,
    /// Panel and row borders.
    pub border:         Rgba,
    /// The accent the shell picks for itself.
    pub accent:         Rgba,
    /// Text readable on the accent.
    pub accent_text:    Rgba,
    /// The ground of a chosen row.
    pub selection:      Rgba,
    /// Text readable on the selection.
    pub selection_text: Rgba,
    /// Failures and danger.
    pub error:          Rgba,
    /// Cautions and warnings.
    pub warning:        Rgba,
    /// Success and health.
    pub success:        Rgba
}

/// The file's name inside the runtime directory.
pub const FILE_NAME: &str = "desktop-colors.toml";

/// Reads the palette the Mandara shell wrote for the look in use, or
/// `None` when no shell wrote one this session or the file is not the
/// desktop colors draft Mandara renders.
#[must_use]
pub fn load() -> Option<DesktopColors> {
    let dir = var_os("XDG_RUNTIME_DIR")?;
    let bytes = read(std::path::Path::new(&dir).join(FILE_NAME)).ok()?;
    parse(&String::from_utf8_lossy(&bytes))
}

/// The header every Mandara file carries: how a reader tells the file
/// to still be Mandara's own.
const HEADER: [&str; 2] = ["version = 1", "name = \"Mandara\""];

/// The roles in the file's order, each with its key.
const ROLES: [(&str, usize); 13] = [
    ("background", 0),
    ("chrome", 1),
    ("sidebar", 2),
    ("text", 3),
    ("text_muted", 4),
    ("border", 5),
    ("accent", 6),
    ("accent_text", 7),
    ("selection", 8),
    ("selection_text", 9),
    ("error", 10),
    ("warning", 11),
    ("success", 12)
];

/// Parses the draft v1 file: the two header lines, then the single
/// table of the look in use, one opaque `#rrggbb` per role.
#[must_use]
pub fn parse(text: &str) -> Option<DesktopColors> {
    let mut lines = text.lines();
    if lines.next()? != HEADER[0] || lines.next()? != HEADER[1] {
        return None;
    }
    let mut in_table = false;
    let mut roles = [None; 13];
    for line in lines {
        let line = line.trim();
        if let Some(table) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            in_table = table == "dark" || table == "light";
            continue;
        }
        if !in_table {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        if let Some(index) = ROLES
            .iter()
            .find(|(name, _)| *name == key.trim())
            .map(|(_, at)| *at)
        {
            roles[index] = Some(color(value)?);
        }
    }
    let [
        background,
        chrome,
        sidebar,
        text,
        text_muted,
        border,
        accent,
        accent_text,
        selection,
        selection_text,
        error,
        warning,
        success
    ] = roles;
    Some(DesktopColors {
        background:     background?,
        chrome:         chrome?,
        sidebar:        sidebar?,
        text:           text?,
        text_muted:     text_muted?,
        border:         border?,
        accent:         accent?,
        accent_text:    accent_text?,
        selection:      selection?,
        selection_text: selection_text?,
        error:          error?,
        warning:        warning?,
        success:        success?
    })
}

/// One opaque six-digit hex colour, the format's only admitted form.
fn color(value: &str) -> Option<Rgba> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let packed = u32::from_str_radix(hex, 16).ok()?;
    Some(gpui::rgb(packed))
}

#[cfg(test)]
mod tests {
    use gpui::rgb;

    use super::parse;

    const DARK: &str = "\
version = 1
name = \"Mandara\"

[dark]
background = \"#101417\"
chrome = \"#1c2024\"
sidebar = \"#181c20\"
text = \"#e0e3e8\"
text_muted = \"#c1c7ce\"
border = \"#8b9198\"
accent = \"#95cdf7\"
accent_text = \"#00344e\"
selection = \"#004c6e\"
selection_text = \"#e0e3e8\"
error = \"#ff9797\"
warning = \"#eacb44\"
success = \"#00dcb6\"
terminal = [
    \"#262a2e\",
]
";

    #[test]
    fn the_mandara_dark_table_reads_into_the_thirteen_roles() {
        let colors = parse(DARK).expect("the live file parses");
        assert_eq!(colors.background, rgb(0x0010_1417));
        assert_eq!(colors.accent, rgb(0x0095_cdf7));
        assert_eq!(colors.success, rgb(0x0000_dcb6));
    }

    #[test]
    fn the_light_table_reads_the_same_way() {
        let light = DARK.replace("[dark]", "[light]");
        let colors = parse(&light).expect("the light look parses");
        assert_eq!(colors.chrome, rgb(0x001c_2024));
    }

    #[test]
    fn a_file_that_is_not_mandara_s_own_reads_as_nothing() {
        let other = DARK.replace("name = \"Mandara\"", "name = \"Noctalia\"");
        assert!(parse(&other).is_none());
    }

    #[test]
    fn a_table_missing_one_role_reads_as_nothing() {
        let broken = DARK.replace("warning = \"#eacb44\"\n", "");
        assert!(parse(&broken).is_none());
    }

    #[test]
    fn a_colour_the_format_does_not_admit_reads_as_nothing() {
        let broken = DARK.replace("accent = \"#95cdf7\"", "accent = \"#95cdf700\"");
        assert!(parse(&broken).is_none());
    }
}
