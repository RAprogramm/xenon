// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Reading the widget files: the parsed status document, the small JSON
//! helpers for broker replies, and the base64 decoder for file bodies.

use std::{collections::HashMap, fmt::Write as _};

/// One parsed `status.env` document: `KEY=value` lines.
#[derive(Clone, Default)]
pub struct Status {
    fields: HashMap<String, String>
}

impl Status {
    /// Parses the document text; unknown lines are kept, malformed ones
    /// skipped.
    pub fn parse(text: &str) -> Self {
        let mut fields = HashMap::new();
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=') {
                fields.insert(key.trim().to_string(), value.trim().to_string());
            }
        }
        Self {
            fields
        }
    }

    /// The value of `key`, empty when missing.
    pub fn get(&self, key: &str) -> &str {
        self.fields.get(key).map_or("", String::as_str)
    }

    /// Whether the server runs.
    pub fn running(&self) -> bool {
        self.get("RUNNING") == "1"
    }

    /// The number behind `key`, 0 when missing or malformed.
    pub fn number(&self, key: &str) -> f64 {
        self.get(key).parse().unwrap_or(0.0)
    }

    /// When the document was written, in milliseconds since the epoch.
    pub fn updated_ms(&self) -> u64 {
        self.get("UPDATED_MS").parse().unwrap_or(0)
    }
}

/// The string value of `key` in a JSON object, unescaped.
pub fn json_str(json: &str, key: &str) -> Option<String> {
    let rest = json.split(&format!("\"{key}\"")).nth(1)?;
    let rest = rest
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{0008}'),
                'f' => out.push('\u{000C}'),
                'u' => {
                    let code: String = chars.by_ref().take(4).collect();
                    if let Some(point) = u32::from_str_radix(&code, 16).ok()
                        && let Some(letter) = char::from_u32(point)
                    {
                        out.push(letter);
                    }
                }
                _ => {}
            },
            letter => out.push(letter)
        }
    }
}

/// The integer value of `key` in a JSON object.
pub fn json_u64(json: &str, key: &str) -> Option<u64> {
    let rest = json.split(&format!("\"{key}\"")).nth(1)?;
    let rest = rest
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .trim_start_matches(|c: char| c.is_ascii_whitespace());
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The value of `key` as text, a number becoming its digits.
pub fn json_id(json: &str, key: &str) -> Option<String> {
    json_str(json, key).or_else(|| json_u64(json, key).map(|value| value.to_string()))
}

/// The objects of a JSON array, bare or under any key.
pub fn json_objects(json: &str) -> Vec<String> {
    let Some(open) = json.find('[') else {
        return Vec::new();
    };
    let mut objects = Vec::new();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut start = None;
    for (at, letter) in json[open..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match letter {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '{' if !in_string => {
                if depth == 0 {
                    start = Some(at);
                }
                depth += 1;
            }
            '}' if !in_string => {
                depth -= 1;
                if depth == 0
                    && let Some(begin) = start
                {
                    objects.push(json[open + begin..=open + at].to_string());
                }
            }
            ']' if !in_string && depth == 0 => break,
            _ => {}
        }
    }
    objects
}

/// Decodes a standard-alphabet base64 body, ignoring whitespace.
pub fn base64_decode(body: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    for (index, &letter) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        table[usize::from(letter)] = u8::try_from(index).unwrap_or(0);
    }
    let mut out = Vec::new();
    let mut window = 0u32;
    let mut bits = 0u32;
    for letter in body.bytes() {
        if letter == b'=' {
            break;
        }
        if letter.is_ascii_whitespace() {
            continue;
        }
        let value = table[letter as usize];
        if value == 255 {
            return None;
        }
        window = (window << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((window >> bits) & 0xFF).unwrap_or(0));
        }
    }
    Some(out)
}

/// A JSON object of the request payloads: string values quoted, numbers raw.
pub fn payload(pairs: &[(&str, PayloadValue)]) -> String {
    let mut out = String::from("{");
    for (index, (key, value)) in pairs.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&quote(key));
        out.push(':');
        match value {
            PayloadValue::Text(text) => out.push_str(&quote(text)),
            PayloadValue::Number(number) => out.push_str(&number.to_string())
        }
    }
    out.push('}');
    out
}

/// One payload field: a JSON string or a JSON number.
pub enum PayloadValue {
    /// A quoted string.
    Text(String),
    /// A bare number.
    Number(u64)
}

/// `s` as a JSON string literal.
fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for letter in s.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            letter if u32::from(letter) < 0x20 => {
                let code = u32::from(letter);
                let _ = write!(out, "\\u{code:04x}");
            }
            letter => out.push(letter)
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_widget_status_document() {
        let status = Status::parse(
            "SCHEMA=1\nUPDATED_MS=1765900000000\nRUNNING=1\nMODEL=qwen4-35b\n\
             DECODE_TOK_S=71.5\nmalformed line\n"
        );
        assert!(status.running());
        assert_eq!(status.get("MODEL"), "qwen4-35b");
        assert!((status.number("DECODE_TOK_S") - 71.5).abs() < f64::EPSILON);
        assert_eq!(status.updated_ms(), 1_765_900_000_000);
        assert_eq!(status.get("MISSING"), "");
        assert!(!Status::parse("RUNNING=0").running());
    }

    #[test]
    fn a_package_document_parses_its_kind_and_served_id() {
        let status = Status::parse(
            "RUNNING=1\nMODEL=my-program\nMODEL_KIND=speech\n\
             MODELS=my-program|my-program|chat|gpu|262144|text"
        );
        assert!(status.running());
        assert_eq!(status.get("MODEL"), "my-program");
        assert_eq!(status.get("MODEL_KIND"), "speech");
        assert_eq!(status.get("MODEL_RECIPE"), "");
    }

    #[test]
    fn decodes_base64_bodies() {
        assert_eq!(base64_decode("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("YWJj").as_deref(), Some(&b"abc"[..]));
        assert_eq!(base64_decode("QUJD\nREVG").as_deref(), Some(&b"ABCDEF"[..]));
        assert_eq!(base64_decode("ab*"), None);
    }

    #[test]
    fn reads_json_replies() {
        let json = r#"{"body":"aGVsbG8=","size":5,"eof":true}"#;
        assert_eq!(json_str(json, "body").as_deref(), Some("aGVsbG8="));
        assert_eq!(json_u64(json, "size"), Some(5));
        let folders =
            json_objects(r#"{"folders":[{"id":"f1","name":"widget"},{"id":"f2","name":"home"}]}"#);
        assert_eq!(folders.len(), 2);
        assert_eq!(json_id(&folders[0], "id").as_deref(), Some("f1"));
        assert_eq!(json_objects("no array here"), Vec::<String>::new());
    }

    #[test]
    fn quotes_payload_values() {
        let body = payload(&[
            ("folder", PayloadValue::Text("a\"b".to_string())),
            ("limit", PayloadValue::Number(60))
        ]);
        assert_eq!(body, r#"{"folder":"a\"b","limit":60}"#);
    }
}
