// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The official site of the upstream author, read as plain text.
//!
//! The site carries what the documentation does not: the patch notes per
//! engine version, the system requirements, the measured numbers. The read
//! keeps a copy in the knowledge base, so the machine never needs the site
//! again to answer them.

use scraper::{Html, Selector};

use crate::error::AppResult;

/// The page of the Halogen Flash product on the official site.
const SITE_URL: &str = "https://peonist.ai/halogen/";

/// The agent string the site edge answers to; the bare client is refused.
const USER_AGENT: &str = "xenon/1.6 (+https://peonist.ai) research reader";

/// Read the official page and render it as readable text.
///
/// # Errors
///
/// Returns an error when the page cannot be read.
pub async fn fetch(client: &reqwest::Client) -> AppResult<String> {
    let html = client
        .get(SITE_URL)
        .header("User-Agent", USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(render(&html))
}

/// The block elements a rendering keeps, in the order a reader reads them.
const BLOCKS: &str = "h1, h2, h3, li, p, td, th";

/// Render the page text: every heading, list item, and paragraph, in the
/// order the page holds them.
///
/// An element that wraps another block element contributes nothing itself —
/// the innermost blocks carry the text, so nothing rides twice.
fn render(html: &str) -> String {
    use std::fmt::Write as _;
    let doc = Html::parse_document(html);
    let mut text = String::new();
    let Ok(blocks) = Selector::parse(BLOCKS) else {
        return text;
    };
    for element in doc.select(&blocks) {
        if element.select(&blocks).next().is_some() {
            continue;
        }
        let flat: String = element
            .text()
            .collect::<Vec<_>>()
            .concat()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if flat.is_empty() {
            continue;
        }
        let name = element.value().name();
        let marks = match name {
            "h1" => "# ",
            "h2" => "## ",
            "h3" => "### ",
            "li" => "- ",
            _ => ""
        };
        let _ = writeln!(text, "{marks}{flat}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;

    #[test]
    fn the_rendering_keeps_headings_items_and_paragraphs_once() {
        let html = "<html><body>
            <section aria-labelledby=\"patch\"><div>
              <h2 id=\"patch\">Patch notes</h2>
              <ol class=\"timeline\">
                <li><h3>0.23.11</h3><p>Loom programs land.</p></li>
                <li><h3>0.23.10</h3><p>Faster long prompts.</p></li>
              </ol>
              <p>Requirements: 128 GB.</p>
            </div></section>
        </body></html>";
        let text = render(html);
        assert!(text.contains("## Patch notes"), "{text}");
        assert!(text.contains("### 0.23.11"), "{text}");
        assert!(text.contains("Loom programs land."), "{text}");
        assert!(text.contains("Requirements: 128 GB."), "{text}");
        assert_eq!(
            text.matches("Patch notes").count(),
            1,
            "the heading rides once: {text}"
        );
        assert_eq!(
            text.matches("Loom programs land.").count(),
            1,
            "the paragraph rides once: {text}"
        );
    }

    #[test]
    fn the_rendering_drops_the_empty_and_the_scripts() {
        let html =
            "<html><body><script>var x = 1;</script><p></p><p> Real text. </p></body></html>";
        let text = render(html);
        assert_eq!(text.trim(), "Real text.");
    }

    #[test]
    fn the_url_names_the_official_page() {
        assert!(SITE_URL.starts_with("https://peonist.ai/"));
    }

    #[test]
    fn the_error_type_stays_constructible() {
        let error = AppError::Generic {
            message: "the site did not answer".to_string()
        };
        assert!(error.to_string().contains("did not answer"));
    }
}
