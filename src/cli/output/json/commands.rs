// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The documents of the commands that describe the tool itself.
//!
//! The tree of commands has its own document, built by `cli::schema`; what
//! lives here is the list of the commands a search reached.

use serde_json::{Value, json};

use crate::cli::find::Hit;

/// The document the `find` command prints with `--json`.
///
/// The items come back in the order the search ranks them, and the total is
/// the count of every hit, so a consumer can tell a full list from a cut one.
///
/// # Arguments
///
/// * `hits` — the commands the search reached.
#[must_use]
pub fn find_document(hits: &[Hit]) -> Value {
    let items: Vec<Value> = hits.iter().map(find_item).collect();
    let total = items.len();
    json!({ "items": items, "total": total })
}

/// One command of the search document.
fn find_item(hit: &Hit) -> Value {
    json!({
        "path": hit.path,
        "about": hit.about,
        "group": hit.group,
        "aliases": hit.aliases,
        "destructive": hit.destructive,
        "matched": hit.matched
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::find_document;
    use crate::cli::find::Hit;

    /// One hit of the shape the search produces.
    fn hit() -> Hit {
        Hit {
            path:        String::from("model remove"),
            about:       String::from("Remove a model and delete its files"),
            group:       Some(String::from("Server")),
            aliases:     vec!["delete".to_string(), "rm".to_string()],
            destructive: true,
            matched:     "name"
        }
    }

    #[test]
    fn the_document_carries_the_items_and_the_total() {
        let document = find_document(&[hit()]);
        assert_eq!(document["total"], json!(1));
        assert_eq!(document["items"][0]["path"], json!("model remove"));
        assert_eq!(document["items"][0]["matched"], json!("name"));
        assert_eq!(document["items"][0]["destructive"], json!(true));
        assert_eq!(document["items"][0]["group"], json!("Server"));
    }
}
