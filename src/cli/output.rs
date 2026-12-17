// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! CLI output — colors, message levels, and prompts.

use std::io::{self, Write};

use crate::error::AppResult;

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

/// Print the next-step hint: dim italic, one line, with the example.
///
/// Every command ends with one, so the user always knows what to do next.
///
/// # Arguments
///
/// * `text` — the next step, with the example inline.
pub fn hint(text: &str) {
    let colors = scheme();
    println!("{}", colors.colorize("dim italic", text));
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

/// Print a line of plain information.
pub fn info(msg: &str) {
    eprintln!("{msg}");
}

/// Print a line that reports something done.
///
/// # Arguments
///
/// * `msg` — what happened.
pub fn ok(msg: &str) {
    let colors = scheme();
    eprintln!("{} {msg}", colors.colorize("green", "●"));
}

/// Print a line that reports something the user should look at.
///
/// # Arguments
///
/// * `msg` — what to look at.
pub fn warn(msg: &str) {
    let colors = scheme();
    eprintln!("{} {msg}", colors.colorize("yellow", "▲"));
}

/// Print a line that reports a failure and end the program.
///
/// # Arguments
///
/// * `msg` — what went wrong.
pub fn err(msg: &str) -> ! {
    let colors = scheme();
    eprintln!("{} {msg}", colors.colorize("red", "✖"));
    std::process::exit(1);
}

/// Format a number with thousands separators.
///
/// Every command formats its big numbers through this one helper, so the
/// whole CLI reads the same.
///
/// # Arguments
///
/// * `n` — the number to format.
#[must_use]
pub fn fmt_num(n: u64) -> String {
    group_digits(&n.to_string())
}

/// Format a whole-number counter that arrives as `f64` with thousands
/// separators.
///
/// The engine reports its token counters as floating-point numbers; the
/// value rounds to the nearest whole token before grouping.
///
/// # Arguments
///
/// * `n` — the counter to format.
#[must_use]
pub fn fmt_count(n: f64) -> String {
    group_digits(&format!("{n:.0}"))
}

/// Insert thousands separators into a string of digits.
fn group_digits(digits: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = digits.chars().rev().collect();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && i % 3 == 0 {
            result.push(',');
        }
        result.push(*c);
    }
    result.chars().rev().collect()
}

/// Print a heading of a report.
///
/// # Arguments
///
/// * `colors` — the colors of the terminal.
/// * `title` — the name of the section.
pub fn heading(colors: &ColorScheme, title: &str) {
    println!("{}", colors.colorize("bold", title));
}

/// Print a labeled value with the labels aligned.
///
/// The label is dim, the value keeps the colors the caller gave it.
///
/// # Arguments
///
/// * `label` — the name of the value.
/// * `value` — the value itself.
pub fn field(label: &str, value: &str) {
    field_w(label, value, LABEL_WIDTH);
}

/// Print a labeled value with custom label width.
///
/// # Arguments
///
/// * `label` — the name of the value.
/// * `value` — the value itself.
/// * `width` — the label column width.
pub fn field_w(label: &str, value: &str, width: usize) {
    let colors = scheme();
    println!(
        "  {}  {value}",
        colors.colorize("dim", &format!("{label:<width$}"))
    );
}

/// Print a labeled value with the label in bold.
///
/// # Arguments
///
/// * `colors` — the colors of the terminal.
/// * `label` — the name of the value.
/// * `value` — the value itself.
pub fn bold_field(colors: &ColorScheme, label: &str, value: &str) {
    let padded = format!("{label:<LABEL_WIDTH$}");
    println!("  {}  {value}", colors.colorize("bold", &padded));
}

/// Print a table row with aligned columns.
///
/// # Arguments
///
/// * `cols` — the cells of the row.
/// * `widths` — the width of every column.
pub fn print_table_row(cols: &[&str], widths: &[usize]) {
    for (index, (col, width)) in cols.iter().zip(widths).enumerate() {
        let padding = if index == cols.len() - 1 { 0 } else { 2 };
        print!("{:<width$}{}", col, " ".repeat(padding), width = width);
    }
    println!();
}

/// Check if a command exists.
///
/// # Arguments
///
/// * `cmd` — the name of the command.
///
/// # Returns
///
/// `true` when the command is on the search path.
#[must_use]
pub fn have(cmd: &str) -> bool {
    which::which(cmd).is_ok()
}

/// Require podman.
///
/// # Errors
///
/// Returns an error when podman is missing.
pub fn require_podman() -> AppResult<()> {
    if !have("podman") {
        err("podman is needed. Run `xenon init` to install it.");
    }
    Ok(())
}

/// Require not running as root.
///
/// # Errors
///
/// Returns an error when the command runs as root.
pub fn require_not_root() -> AppResult<()> {
    let output = std::process::Command::new("id").arg("-u").output()?;
    let uid_str = String::from_utf8_lossy(&output.stdout);
    let uid_str = uid_str.trim();
    if uid_str == "0" {
        err("Don't run this as root (sudo). Run as your normal user.");
    }
    Ok(())
}

/// Prompt for a string with default.
///
/// # Arguments
///
/// * `prompt` — the question to ask.
/// * `default` — the value used when the answer is empty.
///
/// # Returns
///
/// The answer of the user.
///
/// # Errors
///
/// Returns an error when the terminal cannot be read or written.
pub fn ask(prompt: &str, default: &str) -> AppResult<String> {
    print!("  {prompt} [{default}]: ");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let input = input.trim();
    Ok(if input.is_empty() {
        default.to_string()
    } else {
        input.to_string()
    })
}

/// Prompt for a number with default.
///
/// # Arguments
///
/// * `prompt` — the question to ask.
/// * `default` — the value used when the answer is empty.
///
/// # Returns
///
/// The answer of the user.
///
/// # Errors
///
/// Returns an error when the terminal cannot be read or written.
pub fn ask_number(prompt: &str, default: u64) -> AppResult<u64> {
    loop {
        let input = ask(prompt, &default.to_string())?;
        if let Ok(number) = input.parse() {
            return Ok(number);
        }
        eprintln!("  Please enter a number.");
    }
}

/// Prompt for yes/no with default.
///
/// # Arguments
///
/// * `prompt` — the question to ask.
/// * `default_yes` — the answer used when the reply is empty.
///
/// # Returns
///
/// The answer of the user.
///
/// # Errors
///
/// Returns an error when the terminal cannot be read or written.
pub fn ask_yes_no(prompt: &str, default_yes: bool) -> AppResult<bool> {
    let hint = if default_yes { "[Y/n]" } else { "[y/N]" };
    loop {
        print!("  {prompt} {hint}: ");
        io::stdout().flush()?;
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let input = input.trim().to_lowercase();

        if input.is_empty() {
            return Ok(default_yes);
        }

        match input.as_str() {
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => eprintln!("  Please enter y/n")
        }
    }
}

/// Mask a secret for display, keeping only the edges.
///
/// Keys shorter than 8 characters are fully masked.
///
/// # Arguments
///
/// * `value` — the secret to mask.
///
/// # Returns
///
/// The masked secret (first 4 chars + `...` + last 4 chars, or asterisks if
/// shorter than 9 characters).
#[must_use]
pub fn mask_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() < 9 {
        return "*".repeat(chars.len());
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars.iter().rev().take(4).rev().collect();
    format!("{head}...{tail}")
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

    #[test]
    fn test_have() {
        assert!(have("sh"));
        assert!(!have("this_command_definitely_does_not_exist_12345"));
    }
}
