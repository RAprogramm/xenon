// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Colors of the terminal and the scheme every message colors with.

use std::{
    env::var,
    io::{IsTerminal, stdout}
};
/// The width of the labels in a report.
///
/// Every report lines its labels up to this width, so the values of the
/// whole command line up.
pub const LABEL_WIDTH: usize = 14;

/// Initialize colors based on terminal and `NO_COLOR`.
#[must_use]
pub fn init_colors() -> ColorScheme {
    if stdout().is_terminal() && var("NO_COLOR").is_err() {
        ColorScheme::colored()
    } else {
        ColorScheme::plain()
    }
}

/// Color scheme for output.
#[derive(Debug, Clone)]
pub struct ColorScheme {
    pub bold:       String,
    pub dim:        String,
    pub italic:     String,
    pub green:      String,
    pub yellow:     String,
    pub red:        String,
    pub cyan:       String,
    pub blue:       String,
    pub magenta:    String,
    pub teal:       String,
    pub orange:     String,
    pub light_blue: String,
    pub dark_grey:  String,
    pub off:        String
}

impl ColorScheme {
    /// A scheme that always emits ANSI escape sequences.
    ///
    /// Uses a professional palette inspired by modern terminal UIs:
    /// - Light blue (#cde1f0) for headers and accents
    /// - Teal (#95cdf7) for interactive elements
    /// - Orange (#d4a843) for warnings
    /// - Red (#ff6b6b) for errors
    /// - Green (#6bcb77) for success
    /// - Dark grey (#6b7280) for muted text
    ///
    /// # Returns
    ///
    /// The colored scheme.
    #[must_use]
    pub fn colored() -> Self {
        Self {
            bold:       "\x1b[1m".to_string(),
            dim:        "\x1b[2m".to_string(),
            italic:     "\x1b[3m".to_string(),
            green:      "\x1b[38;2;107;203;119m".to_string(),
            yellow:     "\x1b[38;2;212;168;67m".to_string(),
            red:        "\x1b[38;2;255;107;107m".to_string(),
            cyan:       "\x1b[38;2;149;205;247m".to_string(),
            blue:       "\x1b[38;2;100;180;255m".to_string(),
            magenta:    "\x1b[38;2;198;120;221m".to_string(),
            teal:       "\x1b[38;2;20;184;166m".to_string(),
            orange:     "\x1b[38;2;249;168;37m".to_string(),
            light_blue: "\x1b[38;2;205;225;240m".to_string(),
            dark_grey:  "\x1b[38;2;107;114;128m".to_string(),
            off:        "\x1b[0m".to_string()
        }
    }

    /// A scheme that never emits escape sequences.
    ///
    /// # Returns
    ///
    /// The plain scheme.
    #[must_use]
    pub const fn plain() -> Self {
        Self {
            bold:       String::new(),
            dim:        String::new(),
            italic:     String::new(),
            green:      String::new(),
            yellow:     String::new(),
            red:        String::new(),
            cyan:       String::new(),
            blue:       String::new(),
            magenta:    String::new(),
            teal:       String::new(),
            orange:     String::new(),
            light_blue: String::new(),
            dark_grey:  String::new(),
            off:        String::new()
        }
    }

    /// Wrap text in the escape sequence of one color.
    ///
    /// # Arguments
    ///
    /// * `color` — name of the color: bold, dim, dim italic, green, yellow,
    ///   red, cyan, blue, magenta, teal, orange, `light_blue`, `dark_grey`.
    /// * `text` — text to color.
    ///
    /// # Returns
    ///
    /// The colored text.
    #[must_use]
    pub fn colorize(&self, color: &str, text: &str) -> String {
        match color {
            "bold" => format!("{bold}{text}{off}", bold = self.bold, off = self.off),
            "dim" => format!("{dim}{text}{off}", dim = self.dim, off = self.off),
            "dim italic" => {
                format!(
                    "{dim}{italic}{text}{off}",
                    dim = self.dim,
                    italic = self.italic,
                    off = self.off
                )
            }
            "green" => format!("{green}{text}{off}", green = self.green, off = self.off),
            "yellow" => format!("{yellow}{text}{off}", yellow = self.yellow, off = self.off),
            "red" => format!("{red}{text}{off}", red = self.red, off = self.off),
            "cyan" => format!("{cyan}{text}{off}", cyan = self.cyan, off = self.off),
            "blue" => format!("{blue}{text}{off}", blue = self.blue, off = self.off),
            "magenta" => format!(
                "{magenta}{text}{off}",
                magenta = self.magenta,
                off = self.off
            ),
            "teal" => format!("{teal}{text}{off}", teal = self.teal, off = self.off),
            "orange" => format!("{orange}{text}{off}", orange = self.orange, off = self.off),
            "light_blue" => {
                format!(
                    "{light_blue}{text}{off}",
                    light_blue = self.light_blue,
                    off = self.off
                )
            }
            "dark_grey" => {
                format!(
                    "{dark_grey}{text}{off}",
                    dark_grey = self.dark_grey,
                    off = self.off
                )
            }
            _ => text.to_string()
        }
    }
}

/// The colors of the terminal, decided once.
///
/// # Returns
///
/// The color scheme of this terminal.
pub fn scheme() -> &'static ColorScheme {
    static SCHEME: std::sync::OnceLock<ColorScheme> = std::sync::OnceLock::new();
    SCHEME.get_or_init(init_colors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_color_scheme() {
        let colored = ColorScheme::colored();
        let plain = ColorScheme::plain();
        assert_ne!(colored.green, "");
        assert_eq!(plain.green, "");
        assert_eq!(
            colored.colorize("green", "yes"),
            "\x1b[38;2;107;203;119myes\x1b[0m"
        );
        assert_eq!(plain.colorize("green", "yes"), "yes");
    }
}
