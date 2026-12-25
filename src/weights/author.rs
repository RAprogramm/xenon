// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The file sizes and precision the weights author declares in the folder.

use crate::weights::gibibytes_f64;
/// One file the weights author lists with the size they state.
#[derive(Debug, Clone, PartialEq)]
pub struct AuthorFile {
    /// File name in the weights folder.
    pub name:     String,
    /// Size the author states, in GiB.
    pub gib:      f64,
    /// Exact byte count the author prints, when they print one.
    pub bytes:    Option<u64>,
    /// Whether the author calls the file optional.
    pub optional: bool,
    /// The author's note on the same line.
    pub note:     String
}

/// Parse the "What is here" file list and byte table in the author's README.
///
/// # Arguments
///
/// * `readme` — the text of the README in the weights folder.
///
/// # Returns
///
/// The files the author names, with the sizes and notes they printed.
#[must_use]
pub fn parse_file_list(readme: &str) -> Vec<AuthorFile> {
    let Some(section) = readme.split_once("## What is here") else {
        return Vec::new();
    };
    let mut files = Vec::new();
    let mut inside = false;
    for line in section.1.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            inside = !inside;
            continue;
        }
        if inside && let Some(file) = parse_line(trimmed) {
            files.push(file);
        }
        if let Some((name, bytes)) = parse_byte_row(trimmed) {
            if let Some(file) = files.iter_mut().find(|file| file.name == name) {
                file.bytes = Some(bytes);
            } else {
                files.push(AuthorFile {
                    name,
                    gib: gib_from_bytes(bytes),
                    bytes: Some(bytes),
                    optional: false,
                    note: String::new()
                });
            }
        }
    }
    files
}

/// Parse one line of the author's file list.
fn parse_line(line: &str) -> Option<AuthorFile> {
    let mut parts = line.split_whitespace();
    let name = parts.next()?.to_string();
    if !std::path::Path::new(&name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("hgn"))
    {
        return None;
    }
    let size = parts.next()?.parse::<f64>().ok()?;
    let unit = parts.next()?;
    let gib = match unit {
        "GiB" => size,
        "GB" => size * 1_000_000_000.0 / 1_073_741_824.0,
        "MB" => size * 1_000_000.0 / 1_073_741_824.0,
        "KB" => size * 1_000.0 / 1_073_741_824.0,
        _ => return None
    };
    let note = parts.collect::<Vec<_>>().join(" ");
    let optional = note.to_lowercase().contains("optional");
    Some(AuthorFile {
        name,
        gib,
        bytes: None,
        optional,
        note
    })
}

/// Parse a byte-table row that names a weights file and its exact byte count.
fn parse_byte_row(line: &str) -> Option<(String, u64)> {
    let mut parts = line.split('|').map(str::trim);
    let first = parts.next()?;
    if !first.is_empty() {
        return None;
    }
    let name = parts.next()?.trim_matches('`').to_string();
    if !std::path::Path::new(&name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("hgn"))
    {
        return None;
    }
    let bytes: String = parts.next()?.chars().filter(char::is_ascii_digit).collect();
    Some((name, bytes.parse().ok()?))
}

/// Convert exact bytes to GiB.
fn gib_from_bytes(bytes: u64) -> f64 {
    gibibytes_f64(bytes)
}

/// The precision statement the weights author prints in the README.
///
/// # Arguments
///
/// * `readme` — the text of the README in the weights folder.
///
/// # Returns
///
/// The sentence naming the checkpoint's bits per weight, when present.
#[must_use]
pub fn parse_precision(readme: &str) -> Option<String> {
    let section = readme
        .split_once("## Precision")
        .map_or(readme, |(_, rest)| rest);
    section.lines().find_map(|line| {
        line.contains("bits a weight")
            .then(|| {
                line.split('|')
                    .map(str::trim)
                    .find(|part| part.contains("bits a weight"))
                    .unwrap_or(line)
                    .to_string()
            })
            .filter(|sentence| !sentence.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_file_list, parse_precision};

    const README: &str = "## What is here\n\n```\n\
        qwen38-flash-next-v2.hgn                62.1 GiB   the checkpoint (0.15 on)\n\
        qwen38-flash-next-ngram.hgn             47.7 GiB   its lookup table, KEEP THIS\n\
        qwen38-flash-next-ht43.hgn              53.7 GiB   optional (0.16 on): a smaller checkpoint\n\
        tokenizer/                                         flat tokenizer directory\n```\n\n\
        ## Precision\n\n| checkpoint | 62.1 GiB, 4.16 bits a weight on average |\n";

    const HT5: &str = "## What is here\n\n```\n\
        qwen4-35b-a3b-ht5.hgn                 23.4 GB   the checkpoint, HT format, 5 bits a weight\n\
        qwen4-35b-a3b-ht4-ngram.hgn           20.5 GB   the n-gram lookup table\n\
        qwen4-35b-a3b-vision.hgn              893 MB    optional: the vision tower\n```\n\n\
        | file | bytes |\n|---|---|\n\
        | `qwen4-35b-a3b-ht5.hgn` | 23,409,033,216 |\n";

    #[test]
    fn the_author_list_parses_sizes_and_optional_notes() {
        let files = parse_file_list(README);
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].name, "qwen38-flash-next-v2.hgn");
        assert!((files[0].gib - 62.1).abs() < 0.01);
        assert!(!files[0].optional);
        assert!(!files[1].optional);
        assert!(files[2].optional);
    }

    #[test]
    fn the_byte_table_gives_an_exact_size() {
        let files = parse_file_list(HT5);
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].bytes, Some(23_409_033_216));
        assert!(files[2].optional);
    }

    #[test]
    fn the_precision_line_names_bits_per_weight() {
        let precision = parse_precision(README).unwrap();
        assert!(precision.contains("4.16 bits a weight"));
    }

    #[test]
    fn a_folder_without_the_author_list_names_no_files() {
        assert_eq!(parse_file_list("no list here"), Vec::new());
        assert_eq!(parse_precision("no facts"), None);
    }
}
