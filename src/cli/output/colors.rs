// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Colors of the terminal and the scheme every message colors with.

/// The width of the labels in a report.
///
/// Every report lines its labels up to this width, so the values of the
/// whole command line up.
pub const LABEL_WIDTH: usize = 14;

/// Initialize colors based on terminal and `NO_COLOR`.
#[must_use]
pub fn init_colors() -> ColorScheme {
    if atty::is(atty::Stream::Stdout) && std::env::var("NO_COLOR").is_err() {
        ColorScheme::colored()
    } else {
        ColorScheme::plain()
    }
}

/// Color scheme for output.
#[derive(Debug, Clone)]
pub struct ColorScheme {
    pub bold:    String,
    pub dim:     String,
    pub italic:  String,
    pub green:   String,
    pub yellow:  String,
    pub red:     String,
    pub cyan:    String,
    pub magenta: String,
    pub off:     String
}

impl ColorScheme {
    /// A scheme that always emits ANSI escape sequences.
    ///
    /// # Returns
    ///
    /// The colored scheme.
    #[must_use]
    pub fn colored() -> Self {
        Self {
            bold:    "\x1b[1m".to_string(),
            dim:     "\x1b[2m".to_string(),
            italic:  "\x1b[3m".to_string(),
            green:   "\x1b[32m".to_string(),
            yellow:  "\x1b[33m".to_string(),
            red:     "\x1b[31m".to_string(),
            cyan:    "\x1b[36m".to_string(),
            magenta: "\x1b[35m".to_string(),
            off:     "\x1b[0m".to_string()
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
            bold:    String::new(),
            dim:     String::new(),
            italic:  String::new(),
            green:   String::new(),
            yellow:  String::new(),
            red:     String::new(),
            cyan:    String::new(),
            magenta: String::new(),
            off:     String::new()
        }
    }

    /// Wrap text in the escape sequence of one color.
    ///
    /// # Arguments
    ///
    /// * `color` — name of the color: bold, dim, italic, green, yellow, red,
    ///   cyan, magenta.
    /// * `text` — text to color.
    ///
    /// # Returns
    ///
    /// The colored text.
    #[must_use]
    pub fn colorize(&self, color: &str, text: &str) -> String {
        match color {
            "bold" => format!("{}{}{}", self.bold, text, self.off),
            "dim" => format!("{}{}{}", self.dim, text, self.off),
            "italic" => format!("{}{}{}", self.italic, text, self.off),
            "dim italic" => {
                format!("{}{}{}{}", self.dim, self.italic, text, self.off)
            }
            "green" => format!("{}{}{}", self.green, text, self.off),
            "yellow" => format!("{}{}{}", self.yellow, text, self.off),
            "red" => format!("{}{}{}", self.red, text, self.off),
            "cyan" => format!("{}{}{}", self.cyan, text, self.off),
            "magenta" => format!("{}{}{}", self.magenta, text, self.off),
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
        assert_eq!(colored.green, "\x1b[32m");
        assert_eq!(plain.green, "");
        assert_eq!(colored.colorize("green", "yes"), "\x1b[32myes\x1b[0m");
        assert_eq!(plain.colorize("green", "yes"), "yes");
    }
}
