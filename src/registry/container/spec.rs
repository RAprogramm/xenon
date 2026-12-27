// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The container specification podman starts from.

mod build;
mod command;
mod env;
mod mounts;
mod shapes;

pub use env::{non_empty, parse_extra_env};
pub use shapes::{ContainerSpec, NpuMount, VolumeSpec};

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use super::{
        ContainerSpec, VolumeSpec,
        env::{main_model_env, push_configured_env},
        mounts::push_npu_mount,
        parse_extra_env
    };
    use crate::{config::Config, registry::models::ModelKey};

    /// Whether the spec carries the environment pair.
    fn carries(spec: &ContainerSpec, key: &str, value: &str) -> bool {
        spec.env.iter().any(|(k, v)| k == key && v == value)
    }

    #[test]
    fn test_main_model_env_forwards_composable_context() {
        let mut config = Config {
            halogen_composable_context: Some(true),
            halogen_composable_context_floor: Some(8),
            halogen_composable_context_bytes: Some(4096),
            ..Config::default()
        };
        let env = main_model_env(&config, false);
        assert!(
            env.iter()
                .any(|(k, v)| k == "HALOGEN_COMPOSABLE_CONTEXT" && v == "1")
        );
        assert!(
            env.iter()
                .any(|(k, v)| k == "HALOGEN_COMPOSABLE_CONTEXT_FLOOR" && v == "8")
        );
        assert!(
            env.iter()
                .any(|(k, v)| k == "HALOGEN_COMPOSABLE_CONTEXT_BYTES" && v == "4096")
        );
        config.halogen_composable_context = None;
        let env = main_model_env(&config, false);
        assert!(!env.iter().any(|(k, _)| k == "HALOGEN_COMPOSABLE_CONTEXT"));
    }

    #[test]
    fn configured_flags_join_the_env_without_overwriting_the_specials() {
        let config = Config {
            halogen_max_tok: Some(16384),
            halogen_ctx: Some(131_072),
            ..Config::default()
        };
        let mut env = vec![("HALOGEN_CTX".to_string(), "262144".to_string())];
        push_configured_env(&mut env, &config);
        assert!(
            env.iter()
                .any(|(k, v)| k == "HALOGEN_MAX_TOK" && v == "16384")
        );
        let ctx: Vec<&(String, String)> = env.iter().filter(|(k, _)| k == "HALOGEN_CTX").collect();
        assert_eq!(ctx.len(), 1, "the special push wins over the generic pass");
        assert_eq!(ctx[0].1, "262144");
    }

    #[test]
    fn the_configured_context_wins_over_the_model_default() {
        let config = Config {
            halogen_ctx: Some(131_072),
            ..Config::default()
        };
        let spec = ContainerSpec::for_registry_model(ModelKey::Flint, &config).unwrap();
        assert!(carries(&spec, "HALOGEN_CTX", "131072"));
        assert!(
            !spec
                .env
                .iter()
                .any(|(k, v)| k == "HALOGEN_CTX" && v != "131072")
        );
    }

    #[test]
    fn a_registry_model_env_carries_the_configured_flags() {
        let config = Config {
            halogen_max_tok: Some(16384),
            halogen_api_port: Some(9000),
            ..Config::default()
        };
        let spec = ContainerSpec::for_registry_model(ModelKey::Flint, &config).unwrap();
        assert!(carries(&spec, "HALOGEN_MAX_TOK", "16384"));
        assert_eq!(spec.publish_args.container_port, 9000);
    }

    #[test]
    fn extra_env_keeps_spaces_inside_quoted_values() {
        let pairs = parse_extra_env("A=1 B=\"two words\" C='x=y'");
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[0], ("A".to_string(), "1".to_string()));
        assert_eq!(pairs[1], ("B".to_string(), "two words".to_string()));
        assert_eq!(pairs[2], ("C".to_string(), "x=y".to_string()));
    }

    #[test]
    fn extra_env_skips_pairs_without_a_value_sign() {
        let pairs = parse_extra_env("BROKEN D= E=\" \"");
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0], ("D".to_string(), String::new()));
        assert_eq!(pairs[1], ("E".to_string(), " ".to_string()));
    }

    #[test]
    fn the_npu_weights_are_mounted_where_the_engine_reads_them() {
        let root = tempfile::TempDir::new().unwrap();
        let npu_dir = root.path().join("npu-host");
        let models_dir = root.path().join("models");
        create_dir_all(npu_dir.join("model-a")).unwrap();
        write(npu_dir.join("model-a/weights.hgn"), b"fresh-a").unwrap();
        create_dir_all(&models_dir).unwrap();
        let mut volumes = vec![VolumeSpec {
            source:   models_dir.clone(),
            target:   "/models".to_string(),
            readonly: false
        }];
        push_npu_mount(&mut volumes, &npu_dir);
        assert_eq!(volumes.len(), 2);
        assert_eq!(volumes[1].source, npu_dir);
        assert_eq!(volumes[1].target, "/models/npu");
        assert!(
            !volumes[1].readonly,
            "the engine converts a checkpoint in place"
        );
        assert!(
            !models_dir.join("npu").exists(),
            "building a specification carries no bytes into the model folder"
        );
    }
}

#[cfg(test)]
mod cache_mount_tests {
    use std::fs::write;

    use super::ContainerSpec;
    use crate::config::Config;

    /// A configuration the mount tests build on: the recommended image
    /// and a models folder that never needs to exist.
    fn mount_config() -> Config {
        Config {
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            models_dir: Some(std::path::PathBuf::from("/tmp/xenon-spec-models")),
            ..Config::default()
        }
    }

    /// The podman command line the mount tests assert against.
    fn main_cmd(config: &Config) -> String {
        ContainerSpec::for_main_model(config, false, None, None)
            .expect("the spec builds")
            .to_command()
            .join(" ")
    }

    #[test]
    fn a_configured_cache_dir_mounts_into_the_container() {
        let dir = tempfile::TempDir::new().expect("cache dir");
        let mut config = mount_config();
        config.halogen_cache_dir = Some(dir.path().display().to_string());
        let cmd = main_cmd(&config);
        assert!(cmd.contains("-e HALOGEN_CACHE_DIR=/cache"));
        assert!(cmd.contains(":/cache"));
    }

    #[test]
    fn a_configured_record_dir_and_template_mount_too() {
        let dir = tempfile::TempDir::new().expect("records dir");
        let template = dir.path().join("t.jinja");
        write(&template, "template").expect("template file");
        let mut config = mount_config();
        config.halogen_record_dir = Some(dir.path().display().to_string());
        config.halogen_chat_template = Some(template.display().to_string());
        let cmd = main_cmd(&config);
        assert!(cmd.contains("-e HALOGEN_RECORD_DIR=/records"));
        assert!(cmd.contains(":/records"));
        assert!(cmd.contains("-e HALOGEN_CHAT_TEMPLATE=/templates/chat-template.jinja"));
        assert!(cmd.contains("/templates/chat-template.jinja:ro"));
    }

    #[test]
    fn a_chat_template_that_is_not_a_file_mounts_nothing() {
        let mut config = mount_config();
        config.halogen_chat_template = Some("/no/such/template.jinja".to_string());
        let cmd = main_cmd(&config);
        assert!(!cmd.contains("HALOGEN_CHAT_TEMPLATE"));
    }

    #[test]
    fn a_df2_file_rides_the_generic_pass() {
        let mut config = mount_config();
        config.halogen_df2_file = Some("/models/qwen4-35b-a3b-dflash2-mixed.hgn".to_string());
        let cmd = main_cmd(&config);
        assert!(cmd.contains("-e HALOGEN_DF2_FILE=/models/qwen4-35b-a3b-dflash2-mixed.hgn"));
    }

    #[test]
    fn an_empty_cache_dir_mounts_nothing() {
        let mut config = mount_config();
        config.halogen_cache_dir = Some(String::new());
        let cmd = main_cmd(&config);
        assert!(!cmd.contains("HALOGEN_CACHE_DIR"));
        assert!(!cmd.contains(":/cache"));
    }
}

#[cfg(test)]
mod loom_package_tests {
    use std::{fs::write, path::Path};

    use super::ContainerSpec;
    use crate::{config::Config, weights::PACKAGE_MOUNT};

    /// A configuration serving the Loom program package folder.
    fn package_config(dir: &Path) -> Config {
        Config {
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            halogen_checkpoint: Some(dir.display().to_string()),
            ..Config::default()
        }
    }

    #[test]
    fn the_package_folder_mounts_read_only_where_the_engine_reads_it() {
        let root = tempfile::TempDir::new().unwrap();
        write(root.path().join("model.json"), b"{}").unwrap();
        let spec = ContainerSpec::for_main_model(&package_config(root.path()), false, None, None)
            .expect("the package spec builds");
        assert_eq!(spec.volumes.len(), 1, "only the package mounts");
        let volume = &spec.volumes[0];
        assert_eq!(volume.source, root.path());
        assert_eq!(volume.target, PACKAGE_MOUNT);
        assert!(volume.readonly, "the package folder never takes writes");
        assert!(
            spec.env
                .iter()
                .any(|(k, v)| k == "HALOGEN_CHECKPOINT" && v == PACKAGE_MOUNT)
        );
        let host = root.path().display().to_string();
        assert!(
            !spec.env.iter().any(|(_, v)| v.contains(&host)),
            "the host path never leaks into the container env"
        );
    }

    #[test]
    fn the_package_carries_the_shaped_settings_only() {
        let root = tempfile::TempDir::new().unwrap();
        write(root.path().join("model.json"), b"{}").unwrap();
        let config = Config {
            halogen_model_id: Some("loom-demo".to_string()),
            halogen_ctx: Some(16_384),
            halogen_kv_slots: Some(2),
            ..package_config(root.path())
        };
        let spec = ContainerSpec::for_main_model(&config, false, None, None).unwrap();
        let env = &spec.env;
        assert!(
            env.iter()
                .any(|(k, v)| k == "HALOGEN_MODEL_ID" && v == "loom-demo")
        );
        assert!(env.iter().any(|(k, v)| k == "HALOGEN_CTX" && v == "16384"));
        assert!(env.iter().any(|(k, v)| k == "HALOGEN_KV_SLOTS" && v == "2"));
        assert!(
            !env.iter()
                .any(|(k, _)| k == "HALOGEN_DOWNLOAD" || k == "HALOGEN_KV8"),
            "nothing is downloaded or measured for the package"
        );
        let plain = ContainerSpec::for_main_model(&package_config(root.path()), false, None, None)
            .unwrap();
        assert!(
            !plain.env.iter().any(|(k, _)| k == "HALOGEN_KV_SLOTS"),
            "without a shaped setting the package preset bounds the rows"
        );
        assert!(
            !plain.env.iter().any(|(k, _)| k == "HALOGEN_CTX"),
            "the image's native-engine default never rides into a Loom program"
        );
    }

    #[test]
    fn the_cache_folder_mounts_writable_where_the_program_saves() {
        let root = tempfile::TempDir::new().unwrap();
        write(root.path().join("model.json"), b"{}").unwrap();
        let cache = tempfile::TempDir::new().unwrap();
        let config = Config {
            halogen_cache_dir: Some(cache.path().display().to_string()),
            halogen_cache_disk_gib: Some(64),
            halogen_cache_prune_old: Some(true),
            ..package_config(root.path())
        };
        let spec = ContainerSpec::for_main_model(&config, false, None, None).unwrap();
        assert!(
            spec.env
                .iter()
                .any(|(k, v)| k == "HALOGEN_CACHE_DIR" && v == "/cache")
        );
        let mount = spec
            .volumes
            .iter()
            .find(|volume| volume.target == "/cache")
            .expect("the cache folder mounts");
        assert_eq!(mount.source, cache.path());
        assert!(!mount.readonly, "the program saves into the folder");
        assert!(
            spec.env
                .iter()
                .any(|(k, v)| k == "HALOGEN_CACHE_DISK_GIB" && v == "64")
        );
        assert!(
            spec.env
                .iter()
                .any(|(k, v)| k == "HALOGEN_CACHE_PRUNE_OLD" && v == "1")
        );
        let plain = ContainerSpec::for_main_model(&package_config(root.path()), false, None, None)
            .unwrap();
        assert!(
            !plain.env.iter().any(|(k, _)| k == "HALOGEN_CACHE_DIR"),
            "unset, the program's cache stays in memory"
        );
        assert!(
            !plain.volumes.iter().any(|volume| volume.target == "/cache"),
            "no folder is mounted for a cache the settings do not name"
        );
        assert!(
            !plain
                .env
                .iter()
                .any(|(k, _)| k == "HALOGEN_CACHE_DISK_GIB" || k == "HALOGEN_CACHE_PRUNE_OLD"),
            "an unshaped bound never rides into the package"
        );
    }

    #[test]
    fn a_blank_override_never_rides_into_the_package_env() {
        let root = tempfile::TempDir::new().unwrap();
        write(root.path().join("model.json"), b"{}").unwrap();
        let blank = Config {
            halogen_model_id: Some(String::new()),
            ..package_config(root.path())
        };
        let spec = ContainerSpec::for_main_model(&blank, false, None, None).unwrap();
        assert!(
            !spec.env.iter().any(|(k, _)| k == "HALOGEN_MODEL_ID"),
            "a blank override is no id the server could answer as"
        );
        let padded = Config {
            halogen_model_id: Some("  loom-demo  ".to_string()),
            ..package_config(root.path())
        };
        let spec = ContainerSpec::for_main_model(&padded, false, None, None).unwrap();
        assert!(
            spec.env
                .iter()
                .any(|(k, v)| k == "HALOGEN_MODEL_ID" && v == "loom-demo"),
            "the override travels trimmed"
        );
    }
}

#[cfg(test)]
mod api_key_delivery_tests {
    use std::{fs::write, path::PathBuf};

    use super::{ContainerSpec, env::main_model_env};
    use crate::{
        config::Config,
        registry::container::{API_KEY_SECRET, API_KEY_TARGET}
    };

    /// Whether the spec carries the environment pair.
    fn carries(spec: &ContainerSpec, key: &str, value: &str) -> bool {
        spec.env.iter().any(|(k, v)| k == key && v == value)
    }

    /// A configuration with the recommended image and a key.
    fn keyed_config() -> Config {
        Config {
            halogen_image: Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string()),
            halogen_api_key: Some("hl-test".to_string()),
            ..Config::default()
        }
    }

    #[test]
    fn the_api_key_travels_as_a_secret_not_an_env_value() {
        let spec = ContainerSpec::for_checkpointless(
            &keyed_config(),
            None,
            PathBuf::from("/tmp/xenon-key-test.log")
        )
        .unwrap();
        assert!(
            !spec.env.iter().any(|(k, _)| k == "HALOGEN_API_KEY"),
            "the key never sits in the container env"
        );
        assert!(carries(&spec, "HALOGEN_API_KEY_FILE", API_KEY_TARGET));
        assert_eq!(spec.secrets.len(), 1);
        assert_eq!(spec.secrets[0].name, API_KEY_SECRET);
        let cmd = spec.to_command().join(" ");
        assert!(cmd.contains("--secret xenon-halogen-api-key,type=mount"));
        assert!(!cmd.contains("HALOGEN_API_KEY=hl-test"));
    }

    #[test]
    fn a_configured_key_file_is_bound_instead_of_a_secret() {
        let file = tempfile::TempDir::new().unwrap();
        let host = file.path().join("key");
        write(&host, b"hl-test").unwrap();
        let config = Config {
            halogen_api_key_file: Some(host.display().to_string()),
            ..keyed_config()
        };
        let spec = ContainerSpec::for_checkpointless(
            &config,
            None,
            PathBuf::from("/tmp/xenon-key-file-test.log")
        )
        .unwrap();
        assert_eq!(spec.secrets, Vec::new());
        assert!(carries(&spec, "HALOGEN_API_KEY_FILE", API_KEY_TARGET));
        assert!(
            spec.volumes
                .iter()
                .any(|vol| vol.source == host && vol.readonly)
        );
    }

    #[test]
    fn the_model_env_carries_no_key_either() {
        let env = main_model_env(&keyed_config(), false);
        assert!(!env.iter().any(|(k, _)| k == "HALOGEN_API_KEY"));
    }
}
