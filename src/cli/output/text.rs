// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The message levels and report lines the CLI prints.

use super::colors::{ColorScheme, LABEL_WIDTH, scheme};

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
