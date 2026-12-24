// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Prepare host paths for mounts nested inside a read-only bind.

use std::{
    ffi::OsStr,
    fs::symlink_metadata,
    path::{Component, PathBuf}
};

mod walk;

use walk::walk_anchored;

use super::spec::VolumeSpec;
use crate::error::{AppError, AppResult};

/// A mount destination that needs a host path before podman starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountpointRequirement {
    /// The path on the host that must exist for the nested mount.
    pub host_path:        PathBuf,
    /// The source of the read-only bind that covers the destination.
    pub covering_source:  PathBuf,
    /// The destination of the nested mount.
    pub container_target: String,
    /// The destination of the read-only bind that covers it.
    pub covering_target:  String,
    /// The source of the nested mount, used to pick a directory or a file.
    pub source:           PathBuf
}

/// Derive the mountpoints podman would otherwise create under a read-only bind.
///
/// # Arguments
///
/// * `volumes` — the final host mounts of a container specification.
///
/// # Returns
///
/// One requirement for each mount whose nearest covering bind is read-only.
///
/// # Examples
///
/// ```
/// use std::path::PathBuf;
///
/// use xenon::registry::container::{VolumeSpec, plan_mountpoints};
///
/// let volumes = vec![
///     VolumeSpec {
///         source:   PathBuf::from("/models"),
///         target:   "/models".to_string(),
///         readonly: true
///     },
///     VolumeSpec {
///         source:   PathBuf::from("/npu"),
///         target:   "/models/npu".to_string(),
///         readonly: false
///     },
/// ];
/// let plan = plan_mountpoints(&volumes);
/// assert_eq!(plan.len(), 1);
/// assert_eq!(plan[0].host_path, PathBuf::from("/models/npu"));
/// ```
#[must_use]
pub fn plan_mountpoints(volumes: &[VolumeSpec]) -> Vec<MountpointRequirement> {
    let normalized: Vec<Option<String>> = volumes
        .iter()
        .map(|volume| normalize_target(&volume.target))
        .collect();
    let mut requirements = Vec::new();
    for (index, volume) in volumes.iter().enumerate() {
        let Some(target) = normalized[index].as_deref() else {
            continue;
        };
        if !volume.source.is_absolute() {
            continue;
        }
        let cover = volumes
            .iter()
            .enumerate()
            .filter_map(|(other, candidate)| {
                if other == index || !candidate.source.is_absolute() {
                    return None;
                }
                let cover_target = normalized[other].as_deref()?;
                let prefix = format!("{cover_target}/");
                target
                    .strip_prefix(&prefix)
                    .map(|suffix| (cover_target, candidate, suffix))
            })
            .max_by_key(|(cover_target, _, _)| cover_target.len());
        let Some((cover_target, covering_volume, suffix)) = cover else {
            continue;
        };
        if !covering_volume.readonly {
            continue;
        }
        requirements.push(MountpointRequirement {
            host_path:        covering_volume.source.join(suffix),
            covering_source:  covering_volume.source.clone(),
            container_target: target.to_string(),
            covering_target:  cover_target.to_string(),
            source:           volume.source.clone()
        });
    }
    requirements
}

/// Ensure every mountpoint under a read-only bind exists on the host.
///
/// Existing entries are left untouched unless they are a symlink or the wrong
/// type. Missing entries are created as a directory or an empty file to match
/// the nested bind source.
///
/// # Arguments
///
/// * `volumes` — the final host mounts of a container specification.
///
/// # Errors
///
/// Returns an error when a mountpoint cannot be prepared safely.
///
/// # Examples
///
/// ```
/// use std::{fs::create_dir_all, path::PathBuf};
///
/// use xenon::registry::container::{VolumeSpec, prepare_mountpoints};
///
/// let root = tempfile::TempDir::new().unwrap();
/// let models = root.path().join("models");
/// create_dir_all(&models).unwrap();
/// let volumes = vec![VolumeSpec {
///     source:   models.clone(),
///     target:   "/models".to_string(),
///     readonly: true
/// }];
/// prepare_mountpoints(&volumes).unwrap();
/// ```
pub fn prepare_mountpoints(volumes: &[VolumeSpec]) -> AppResult<()> {
    for requirement in plan_mountpoints(volumes) {
        ensure_mountpoint(&requirement)?;
    }
    Ok(())
}

fn normalize_target(target: &str) -> Option<String> {
    if !target.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other)
        }
    }
    Some(format!("/{}", parts.join("/")))
}

fn ensure_mountpoint(requirement: &MountpointRequirement) -> AppResult<()> {
    let source = symlink_metadata(&requirement.source).map_err(|error| AppError::Generic {
        message: format!(
            "Cannot prepare {}: the mount source is unreadable ({error}).",
            requirement.host_path.display()
        )
    })?;
    let wants_directory = if source.is_dir() {
        true
    } else if source.is_file() {
        false
    } else {
        return Err(AppError::Generic {
            message: format!(
                "Cannot prepare {}: the mount source is neither a directory nor a file.",
                requirement.source.display()
            )
        });
    };
    let relative = requirement
        .host_path
        .strip_prefix(&requirement.covering_source)
        .unwrap_or_else(|_| "".as_ref());
    let segments: Vec<&OsStr> = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name),
            _ => None
        })
        .collect();
    if segments.is_empty() {
        return Ok(());
    }
    walk_anchored(&requirement.covering_source, &segments, wants_directory)
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, read_dir, symlink_metadata, write};
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    fn volume(source: PathBuf, target: &str, readonly: bool) -> VolumeSpec {
        VolumeSpec {
            source,
            target: target.to_string(),
            readonly
        }
    }

    #[test]
    fn plans_a_mountpoint_under_a_read_only_bind() {
        let volumes = vec![
            volume(PathBuf::from("/models"), "/models", true),
            volume(PathBuf::from("/npu"), "/models/npu", false),
        ];
        let plan = plan_mountpoints(&volumes);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].host_path, PathBuf::from("/models/npu"));
        assert_eq!(plan[0].covering_source, PathBuf::from("/models"));
        assert_eq!(plan[0].container_target, "/models/npu");
        assert_eq!(plan[0].covering_target, "/models");
        assert_eq!(plan[0].source, PathBuf::from("/npu"));
    }

    #[test]
    fn skips_mounts_under_a_writable_bind() {
        let volumes = vec![
            volume(PathBuf::from("/models"), "/models", true),
            volume(PathBuf::from("/nested"), "/models/nested", false),
            volume(PathBuf::from("/deep"), "/models/nested/deep", false),
        ];
        let plan = plan_mountpoints(&volumes);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].host_path, PathBuf::from("/models/nested"));
    }

    #[test]
    fn picks_the_nearest_read_only_cover() {
        let volumes = vec![
            volume(PathBuf::from("/models"), "/models", true),
            volume(PathBuf::from("/inner"), "/models/inner", true),
            volume(PathBuf::from("/npu"), "/models/inner/npu", false),
        ];
        let plan = plan_mountpoints(&volumes);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[1].host_path, PathBuf::from("/inner/npu"));
        assert_eq!(plan[1].covering_target, "/models/inner");
    }

    #[test]
    fn ignores_relative_and_root_mounts() {
        let volumes = vec![
            volume(PathBuf::from("/models"), "/models", true),
            volume(PathBuf::from("relative"), "models/relative", false),
            volume(PathBuf::from("/npu"), "/models", false),
        ];
        assert_eq!(plan_mountpoints(&volumes), Vec::new());
    }

    #[test]
    fn creates_a_directory_mountpoint_and_leaves_it_empty() {
        let root = TempDir::new().unwrap();
        let models = root.path().join("models");
        let npu = root.path().join("npu-host");
        create_dir_all(&models).unwrap();
        create_dir_all(&npu).unwrap();
        let volumes = vec![
            volume(models.clone(), "/models", true),
            volume(npu, "/models/npu", false),
        ];
        prepare_mountpoints(&volumes).unwrap();
        let mountpoint = models.join("npu");
        assert!(mountpoint.is_dir());
        assert_eq!(read_dir(&mountpoint).unwrap().count(), 0);
        prepare_mountpoints(&volumes).unwrap();
        assert!(mountpoint.is_dir());
    }

    #[test]
    fn creates_a_file_mountpoint_for_a_file_bind() {
        let root = TempDir::new().unwrap();
        let models = root.path().join("models");
        let file = root.path().join("config.json");
        create_dir_all(&models).unwrap();
        write(&file, b"{}").unwrap();
        let volumes = vec![
            volume(models.clone(), "/models", true),
            volume(file, "/models/config.json", false),
        ];
        prepare_mountpoints(&volumes).unwrap();
        assert!(models.join("config.json").is_file());
    }

    #[test]
    fn refuses_a_symlink_in_the_mountpoint_path() {
        let root = TempDir::new().unwrap();
        let models = root.path().join("models");
        let npu = root.path().join("npu-host");
        let outside = root.path().join("outside");
        create_dir_all(&models).unwrap();
        create_dir_all(&npu).unwrap();
        create_dir_all(&outside).unwrap();
        #[cfg(unix)]
        symlink(&outside, models.join("npu")).unwrap();
        let volumes = vec![
            volume(models.clone(), "/models", true),
            volume(npu, "/models/npu", false),
        ];
        let error = prepare_mountpoints(&volumes).unwrap_err();
        assert!(error.to_string().contains("symlink"), "got: {error}");
        assert!(
            symlink_metadata(models.join("npu"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn refuses_a_wrong_type_at_the_mountpoint() {
        let root = TempDir::new().unwrap();
        let models = root.path().join("models");
        let npu = root.path().join("npu-host");
        create_dir_all(&models).unwrap();
        create_dir_all(&npu).unwrap();
        write(models.join("npu"), b"blocker").unwrap();
        let volumes = vec![
            volume(models, "/models", true),
            volume(npu, "/models/npu", false),
        ];
        let error = prepare_mountpoints(&volumes).unwrap_err();
        assert!(error.to_string().contains("file blocks"));
    }

    #[test]
    fn refuses_a_missing_nested_bind_source() {
        let root = TempDir::new().unwrap();
        let models = root.path().join("models");
        create_dir_all(&models).unwrap();
        let volumes = vec![
            volume(models.clone(), "/models", true),
            volume(root.path().join("missing"), "/models/npu", false),
        ];
        let error = prepare_mountpoints(&volumes).unwrap_err();
        assert!(error.to_string().contains("mount source is unreadable"));
        assert!(!models.join("npu").exists());
    }

    #[test]
    fn refuses_a_directory_at_a_file_mountpoint() {
        let root = TempDir::new().unwrap();
        let models = root.path().join("models");
        let file = root.path().join("config.json");
        create_dir_all(&models).unwrap();
        write(&file, b"{}").unwrap();
        create_dir_all(models.join("config.json")).unwrap();
        let volumes = vec![
            volume(models, "/models", true),
            volume(file, "/models/config.json", false),
        ];
        let error = prepare_mountpoints(&volumes).unwrap_err();
        assert!(error.to_string().contains("directory blocks"));
    }

    #[test]
    fn refuses_a_symlink_in_an_intermediate_segment() {
        let root = TempDir::new().unwrap();
        let models = root.path().join("models");
        let npu = root.path().join("npu-host");
        let outside = root.path().join("outside");
        create_dir_all(&models).unwrap();
        create_dir_all(&npu).unwrap();
        create_dir_all(&outside).unwrap();
        #[cfg(unix)]
        symlink(&outside, models.join("npu")).unwrap();
        let volumes = vec![
            volume(models, "/models", true),
            volume(npu, "/models/npu/deep", false),
        ];
        let error = prepare_mountpoints(&volumes).unwrap_err();
        assert!(error.to_string().contains("symlink"), "got: {error}");
        assert!(!outside.join("deep").exists());
    }

    #[test]
    fn normalizes_trailing_slashes_and_dot_segments() {
        let volumes = vec![
            volume(PathBuf::from("/models"), "/models/", true),
            volume(PathBuf::from("/npu"), "/models/./npu/", false),
        ];
        let plan = plan_mountpoints(&volumes);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].host_path, PathBuf::from("/models/npu"));
    }
}
