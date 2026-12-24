// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The disk report: what this machine holds and does not use.
//!
//! The report reads the settings and the files, never a list written for one
//! machine. The models folder comes from the setting the machine runs with,
//! the model files it needs come from the checkpoint the settings select, and
//! the small models come from the setting that names them. Whatever is left
//! under the models folder is what this machine does not use.

#[cfg(test)]
mod tests {
    use std::{
        fs::{create_dir_all, write},
        path::{Path, PathBuf}
    };

    use tempfile::{Builder, TempDir};

    use super::*;
    use crate::{config::Config, error::AppError};

    const GIB: u64 = 1 << 30;

    /// The gibibytes a test file declares; the disk holds no bytes of it.
    fn gibibyte(bytes: u64) -> u64 {
        bytes * GIB
    }

    const fn gibibytes_printed(bytes: u64) -> u64 {
        (bytes + GIB / 2) / GIB
    }

    fn size_text(bytes: u64) -> String {
        format!("{} GiB", gibibytes_printed(bytes))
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

mod artifact;
mod collect;

pub use artifact::{Reason, UnusedArtifact};
pub use collect::{collect, models_root};
