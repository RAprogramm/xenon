// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The disk report: what this machine holds and does not use.
//!
//! The report reads the settings and the files, never a list written for one
//! machine. The models folder comes from the setting the machine runs with,
//! the model files it needs come from the checkpoint the settings select, and
//! the small models come from the setting that names them. Whatever is left
//! under the models folder is what this machine does not use.

use std::{
    fs::{metadata, read_dir},
    path::{Path, PathBuf}
};

use crate::{
    cli::output::{heading, hint, scheme},
    config::{Config, fields, state},
    error::{AppError, AppResult},
    registry::{
        model_dir,
        models::{MODEL_KEYS, ModelKey},
        size::dir_size_recursive
    },
    weights::{
        CHECKPOINT_FILE_HT43, CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, LEGACY_OVERLAY_FILE,
        SPEED_OVERLAY_FILE, VISION_FILE, quant_files_for_checkpoint, selected_checkpoint
    }
};

/// The folder name the small models keep the source they were converted from
/// in, beside the model the converter wrote.
const CONVERTER_SOURCE: &str = "hf";

/// The bytes in one gibibyte.
const GIB: u64 = 1 << 30;

/// One artifact this machine holds and does not use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusedArtifact {
    /// The path of the artifact under the models folder, as the report prints
    /// it.
    pub path:   PathBuf,
    /// The bytes the artifact takes on disk.
    pub bytes:  u64,
    /// Why the machine does not use it.
    pub reason: Reason
}

/// Why a machine does not use an artifact it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// A second size of the model the settings name.
    AnotherSize,
    /// A model the registry lists that nothing serves.
    UnservedModel,
    /// The source folder a converter keeps beside the model it wrote.
    ConverterSource,
    /// A folder that holds nothing.
    EmptyFolder,
    /// No setting names it.
    Unnamed
}

impl Reason {
    /// The words the report prints beside the size.
    #[must_use]
    pub const fn words(&self) -> &'static str {
        match self {
            Self::AnotherSize => "a second size of the model in this folder",
            Self::UnservedModel => "a model the registry lists; nothing serves it",
            Self::ConverterSource => "the source a converter keeps beside the model",
            Self::EmptyFolder => "an empty folder; nothing was downloaded into it",
            Self::Unnamed => "no setting names it"
        }
    }
}

/// The models folder the report reads: the parent of the folder the settings
/// name as the model folder.
///
/// Every model folder sits beside the one the settings name, so one setting
/// moves all of them.
#[must_use]
pub(crate) fn models_root(config: &Config) -> PathBuf {
    model_dir(ModelKey::Qwen, config)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("/"), Path::to_path_buf)
}

/// Collect every artifact under the models folder that this machine does not
/// use.
///
/// The settings name the model folder and the small models, the state file
/// names the model the machine used last, and the registry names the models it
/// knows. Whatever the three leave under the models folder is unused: a second
/// size of the model, a model nothing serves, the source a converter keeps
/// beside the model, or a folder that holds nothing.
///
/// # Arguments
///
/// * `config` — the settings the machine runs with.
/// * `state_file` — the file the machine state lives in.
///
/// # Errors
///
/// Returns an error when the models folder the settings name does not exist.
#[must_use = "the report is the answer; use the artifacts it names"]
pub fn collect(config: &Config, state_file: &Path) -> AppResult<Vec<UnusedArtifact>> {
    let root = models_root(config);
    if !root.is_dir() {
        return Err(AppError::WeightsDirMissing {
            path: root.display().to_string()
        });
    }
    let model_folder = model_dir(ModelKey::Qwen, config);
    let npu_folder = root.join("npu");
    let last_used = state::last_used_name_at(state_file);
    let mut found = Vec::new();
    let entries = read_dir(&root).map_err(AppError::from)?;
    for entry in entries.flatten() {
        let Some(name) = file_name(&entry) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path == model_folder {
            found.extend(unused_model_files(config, &root, &model_folder));
            continue;
        }
        if path == npu_folder {
            found.extend(unused_npu_models(config, &root, &npu_folder));
            continue;
        }
        if last_used.as_deref() == Some(name.as_str()) {
            continue;
        }
        found.push(UnusedArtifact {
            path:   relative_to(&root, &path),
            bytes:  bytes_of(&path),
            reason: reason_for(&path, &name)
        });
    }
    found.sort_by(|left, right| {
        right
            .bytes
            .cmp(&left.bytes)
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(found)
}

/// The name of a folder entry, when the file system spells it in text.
fn file_name(entry: &std::fs::DirEntry) -> Option<String> {
    entry.file_name().to_str().map(str::to_string)
}

/// The path of an artifact as the report prints it: under the models folder.
fn relative_to(root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(root).unwrap_or(path).to_path_buf()
}

/// The bytes an artifact takes on disk, counted as the files under it count.
fn bytes_of(path: &Path) -> u64 {
    if path.is_dir() {
        dir_size_recursive(path)
    } else {
        metadata(path).map_or(0, |meta| meta.len())
    }
}

/// The gibibytes a report prints for a number of bytes, rounded to whole.
const fn gibibytes_printed(bytes: u64) -> u64 {
    (bytes + GIB / 2) / GIB
}

/// The size a report prints for a number of bytes, in whole gibibytes.
fn size_text(bytes: u64) -> String {
    format!("{} GiB", gibibytes_printed(bytes))
}

/// Why an artifact the machine does not use sits where it does.
fn reason_for(path: &Path, name: &str) -> Reason {
    if bytes_of(path) == 0 {
        return Reason::EmptyFolder;
    }
    if MODEL_KEYS.iter().any(|key| key.as_str() == name) {
        Reason::UnservedModel
    } else {
        Reason::Unnamed
    }
}

/// The model files in the settings folder that the machine does not use.
///
/// The settings select one checkpoint; the lookup table it shares and the
/// vision file it asks for stay. Any other size of the model is a second copy
/// of it, and any other file the settings never name.
fn unused_model_files(config: &Config, root: &Path, folder: &Path) -> Vec<UnusedArtifact> {
    let selected = selected_checkpoint(config);
    let needed = quant_files_for_checkpoint(&selected);
    let named = setting_values(config);
    let mut found = Vec::new();
    let Ok(entries) = read_dir(folder) else {
        return found;
    };
    for entry in entries.flatten() {
        let Some(name) = file_name(&entry) else {
            continue;
        };
        if !has_model_extension(&entry) || needed.contains(&name) {
            continue;
        }
        if name == VISION_FILE && config.halogen_vision_tower == Some(true) {
            continue;
        }
        if named.iter().any(|value| value.contains(&name)) {
            continue;
        }
        let path = entry.path();
        found.push(UnusedArtifact {
            path:   relative_to(root, &path),
            bytes:  bytes_of(&path),
            reason: if is_model_size(&name) {
                Reason::AnotherSize
            } else {
                Reason::Unnamed
            }
        });
    }
    found
}

/// Whether an entry is a model file of the folder it sits in.
fn has_model_extension(entry: &std::fs::DirEntry) -> bool {
    entry
        .path()
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("hgn"))
}

/// Whether a file is one of the sizes of the model the release ships.
fn is_model_size(name: &str) -> bool {
    matches!(
        name,
        CHECKPOINT_FILE_V2
            | CHECKPOINT_FILE_HT43
            | CHECKPOINT_FILE_LEGACY
            | LEGACY_OVERLAY_FILE
            | SPEED_OVERLAY_FILE
    )
}

/// Every value the settings carry, in the words the settings file holds them.
///
/// A file a setting names is one the machine runs, so the report leaves it
/// out even when the name of the file is not one the model layer knows.
fn setting_values(config: &Config) -> Vec<String> {
    fields::all_keys()
        .into_iter()
        .filter_map(|key| fields::try_get_all(config, key))
        .collect()
}

/// The small models the settings do not name, and the source folders the ones
/// it does name keep beside the models.
fn unused_npu_models(config: &Config, root: &Path, folder: &Path) -> Vec<UnusedArtifact> {
    let wanted = config
        .halogen_npu_models
        .clone()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect::<Vec<String>>();
    let mut found = Vec::new();
    let Ok(entries) = read_dir(folder) else {
        return found;
    };
    for entry in entries.flatten() {
        let Some(name) = file_name(&entry) else {
            continue;
        };
        let path = entry.path();
        if !wanted.contains(&name) {
            found.push(UnusedArtifact {
                path:   relative_to(root, &path),
                bytes:  bytes_of(&path),
                reason: Reason::Unnamed
            });
            continue;
        }
        let source = path.join(CONVERTER_SOURCE);
        if source.is_dir() {
            found.push(UnusedArtifact {
                path:   relative_to(root, &source),
                bytes:  bytes_of(&source),
                reason: Reason::ConverterSource
            });
        }
    }
    found
}

/// Print the report of what this machine holds and does not use.
///
/// The report names every artifact, the size it takes, and the reason the
/// machine does not use it. It removes nothing: the space comes back when the
/// reader removes the artifact themselves.
///
/// # Errors
///
/// Returns an error when the models folder the settings name does not exist.
pub fn show(config: &Config) -> AppResult<()> {
    let colors = scheme();
    let artifacts = collect(config, &state::state_file_path())?;
    heading(colors, "Unused — what this machine does not use");
    println!(
        "  {}",
        colors.colorize("dim", &models_root(config).display().to_string())
    );
    if artifacts.is_empty() {
        println!("  nothing — every file under this folder serves the model");
        hint("Next: what the machine serves — `xenon model status`");
        return Ok(());
    }
    for artifact in &artifacts {
        println!(
            "  {}  {}  {}",
            colors.colorize("cyan", &format!("{:<44}", artifact.path.display())),
            colors.colorize("green", &format!("{:>6}", size_text(artifact.bytes))),
            artifact.reason.words()
        );
    }
    let total: u64 = artifacts
        .iter()
        .map(|artifact| gibibytes_printed(artifact.bytes))
        .sum();
    println!(
        "  {}",
        colors.colorize(
            "bold",
            &format!("Removes nothing. Removing them frees {total} GiB.")
        )
    );
    hint("Next: what the machine serves — `xenon model status`");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use tempfile::{Builder, TempDir};

    use super::*;

    /// The gibibytes a test file declares; the disk holds no bytes of it.
    fn gibibyte(bytes: u64) -> u64 {
        bytes * GIB
    }

    /// A file of a declared size, sparse: the disk writes no bytes of it.
    fn sized_file(path: &Path, gib: u64) {
        create_dir_all(path.parent().expect("a parent")).expect("the folder");
        let file = std::fs::File::create(path).expect("the file");
        file.set_len(gibibyte(gib)).expect("the size");
    }

    /// A sandbox of its own: a settings file, a models folder, and a state
    /// file, none of them touching the machine.
    fn sandbox(tag: &str) -> (TempDir, Config) {
        let root = Builder::new()
            .prefix(&format!("xenon-unused-{tag}-"))
            .tempdir()
            .expect("the sandbox");
        let models = root.path().join("models");
        let settings = root.path().join("config.env");
        write(
            &settings,
            format!(
                "MODELS_DIR={}\nHALOGEN_VISION_TOWER=1\nHALOGEN_NPU_MODELS=qwen3-tts-0.6b-customvoice\n",
                models.join("qwen").display()
            )
        )
        .expect("the settings");
        write(root.path().join("state.env"), "LAST_MODEL=swift-x\n").expect("the state");
        let config = Config::load_ignoring_unknown_keys(&settings).expect("the settings parse");
        assert_eq!(
            config.models_dir.as_deref(),
            Some(models.join("qwen").as_path())
        );
        (root, config)
    }

    /// The models folder of a sandbox.
    fn models_of(root: &Path) -> PathBuf {
        root.join("models")
    }

    /// The whole sandbox the report reads: the model in use, the models
    /// nothing serves, the small models, and the empty folder.
    fn fill(root: &Path) {
        let models = models_of(root);
        sized_file(&models.join("qwen/qwen38-flash-next-v2.hgn"), 1);
        sized_file(&models.join("qwen/qwen38-flash-next-ht43.hgn"), 3);
        sized_file(&models.join("qwen/qwen38-flash-next-ngram.hgn"), 1);
        sized_file(&models.join("qwen/qwen38-flash-next-vision.hgn"), 1);
        sized_file(&models.join("qwen/qwen38-flash-next-mtp.hgn"), 1);
        sized_file(&models.join("qwen4-35b/qwen4-35b-a3b-ht4.hgn"), 4);
        sized_file(&models.join("inkling/inkling-2-mini.hgn"), 2);
        create_dir_all(models.join("qwen27b")).expect("the empty folder");
        sized_file(&models.join("swift-x/qwen4.hgn"), 2);
        sized_file(
            &models.join("npu/qwen3-tts-0.6b-customvoice/qwen3-tts-0.6b-customvoice.hnpw"),
            1
        );
        sized_file(
            &models.join("npu/qwen3-tts-0.6b-customvoice/hf/model.safetensors"),
            5
        );
        sized_file(&models.join("npu/flux2-klein-4b/flux2-klein-4b.hnpw"), 1);
    }

    /// The paths a report names, in the order it names them.
    fn paths_of(artifacts: &[UnusedArtifact]) -> Vec<String> {
        artifacts
            .iter()
            .map(|artifact| artifact.path.display().to_string())
            .collect()
    }

    /// The same list a test writes by hand.
    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_string()).collect()
    }

    #[test]
    fn every_artifact_the_machine_does_not_use_is_named() {
        let (root, config) = sandbox("names");
        fill(root.path());
        let found = collect(&config, &root.path().join("state.env")).expect("the report");
        assert_eq!(
            paths_of(&found),
            names(&[
                "npu/qwen3-tts-0.6b-customvoice/hf",
                "qwen4-35b",
                "qwen/qwen38-flash-next-ht43.hgn",
                "inkling",
                "npu/flux2-klein-4b",
                "qwen/qwen38-flash-next-mtp.hgn",
                "qwen27b"
            ])
        );
        let reasons: Vec<Reason> = found.iter().map(|artifact| artifact.reason).collect();
        assert_eq!(
            reasons,
            [
                Reason::ConverterSource,
                Reason::UnservedModel,
                Reason::AnotherSize,
                Reason::UnservedModel,
                Reason::Unnamed,
                Reason::Unnamed,
                Reason::EmptyFolder
            ]
        );
    }

    #[test]
    fn every_named_artifact_carries_its_size() {
        let (root, config) = sandbox("sizes");
        fill(root.path());
        let found = collect(&config, &root.path().join("state.env")).expect("the report");
        let sizes: Vec<String> = found
            .iter()
            .map(|artifact| size_text(artifact.bytes))
            .collect();
        assert_eq!(
            sizes,
            [
                "5 GiB", "4 GiB", "3 GiB", "2 GiB", "1 GiB", "1 GiB", "0 GiB"
            ]
        );
    }

    #[test]
    fn the_total_is_the_sum_of_what_is_named() {
        let (root, config) = sandbox("total");
        fill(root.path());
        let found = collect(&config, &root.path().join("state.env")).expect("the report");
        let total: u64 = found
            .iter()
            .map(|artifact| gibibytes_printed(artifact.bytes))
            .sum();
        assert_eq!(total, 16);
        assert_eq!(size_text(gibibyte(16)), "16 GiB");
    }

    #[test]
    fn the_model_the_settings_name_is_not_reported() {
        let (root, config) = sandbox("in-use");
        fill(root.path());
        let found = collect(&config, &root.path().join("state.env")).expect("the report");
        let paths = paths_of(&found);
        assert!(!paths.contains(&"qwen".to_string()));
        assert!(!paths.iter().any(|path| path.contains("v2.hgn")));
        assert!(!paths.iter().any(|path| path.contains("ngram.hgn")));
        assert!(!paths.iter().any(|path| path.contains("vision.hgn")));
        assert!(!paths.contains(&"npu/qwen3-tts-0.6b-customvoice".to_string()));
    }

    #[test]
    fn the_model_the_machine_used_last_is_not_reported() {
        let (root, config) = sandbox("last");
        fill(root.path());
        let state = root.path().join("state.env");
        write(&state, "LAST_MODEL=swift-x\n").expect("the state");
        let found = collect(&config, &state).expect("the report");
        assert!(!paths_of(&found).contains(&"swift-x".to_string()));
    }

    #[test]
    fn a_file_a_setting_names_is_not_reported() {
        let (root, _config) = sandbox("named");
        fill(root.path());
        let settings = root.path().join("config.env");
        write(
            &settings,
            format!(
                "MODELS_DIR={}\nHALOGEN_MTP_HEAD=qwen38-flash-next-mtp.hgn\n",
                models_of(root.path()).join("qwen").display()
            )
        )
        .expect("the settings");
        let config = Config::load_ignoring_unknown_keys(&settings).expect("the settings parse");
        let found = collect(&config, &root.path().join("state.env")).expect("the report");
        assert!(!paths_of(&found).contains(&"qwen/qwen38-flash-next-mtp.hgn".to_string()));
    }

    #[test]
    fn a_models_folder_that_is_not_there_is_an_error() {
        let root = Builder::new()
            .prefix("xenon-unused-missing-")
            .tempdir()
            .expect("the sandbox");
        let settings = root.path().join("config.env");
        write(
            &settings,
            format!(
                "MODELS_DIR={}\n",
                root.path().join("nowhere/qwen").display()
            )
        )
        .expect("the settings");
        let config = Config::load_ignoring_unknown_keys(&settings).expect("the settings parse");
        assert!(matches!(
            collect(&config, &root.path().join("state.env")),
            Err(AppError::WeightsDirMissing { .. })
        ));
    }
}
