// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The description `xenon model --dry-run` prints, one function per command
//! that would change the machine.
//!
//! Every description opens with the shared heading, names the folder, the
//! space, and the pull or the deletion in the lines beside it, and closes with
//! the command the user runs to make the change happen. The three commands
//! answer with plain text: none of them carries `--json`, so there is no
//! second shape to keep in step.

use std::path::Path;

use crate::{
    cli::output::{
        dry_run::{close, note, open},
        field
    },
    registry::LocalModel,
    size::gib_of
};

/// Describe an install: the folder the files land in, the download, and the
/// pull the engine version takes.
///
/// `download` is `None` when the model files are already on disk, and the
/// description says so instead of naming a size.
///
/// # Arguments
///
/// * `name` — the model, as the reader knows it.
/// * `target` — the key or the name `xenon model install` takes.
/// * `dir` — the folder the model files land in.
/// * `download` — the size the download takes, when there is one.
/// * `image` — the engine version the install pulls, when the model names one.
pub fn describe_install(
    name: &str,
    target: &str,
    dir: &Path,
    download: Option<&str>,
    image: Option<&str>
) {
    open("Install");
    field("Model", name);
    if let Some(size) = download {
        field("Directory", &dir.display().to_string());
        field("Download", size);
        if let Some(image) = image {
            field("Halogen Flash", &format!("pull {image}"));
        }
        close(
            &format!("xenon model install {target}"),
            "download the files"
        );
    } else {
        field("Status", &format!("already installed at {}", dir.display()));
        close(&format!("xenon model use {target}"), "load the model");
    }
}

/// Describe a removal: the folder that goes, the space it frees, and the
/// entry that leaves the model list.
///
/// # Arguments
///
/// * `name` — the model, as the reader knows it.
/// * `target` — the key or the name `xenon model remove` takes.
/// * `dir` — the folder the model files live in.
/// * `size` — the space the folder takes, as text.
/// * `catalog` — whether the model is an added one, so its entry leaves the
///   model list along with the folder.
pub fn describe_remove(name: &str, target: &str, dir: &Path, size: &str, catalog: bool) {
    open("Remove");
    field("Model", name);
    field("Deletes", &dir.display().to_string());
    field("Frees", size);
    if catalog {
        field("Model list", "the entry leaves it");
    }
    close(
        &format!("xenon model remove {target}"),
        "delete the folder and free the space"
    );
}

/// Describe an add: the source a scan reads and the models it would bring
/// into the catalog, each with the space it takes.
///
/// Nothing is written here. The scan reads the listing, the description names
/// the records it would add, and the catalog stays as it is.
///
/// # Arguments
///
/// * `source` — the author or the repository the scan reads, as it reads it.
/// * `found` — the models the scan would add, in the order it found them.
pub fn describe_add(source: &str, found: &[LocalModel]) {
    open("Add");
    field("Source", source);
    field("New models", &found.len().to_string());
    for model in found {
        note(&format!(
            "  {}  {}",
            model.model.hf_repo,
            gib_of(model.model.total_bytes())
        ));
    }
    close(
        &format!("xenon model add {source}"),
        "add them to the model list"
    );
}
