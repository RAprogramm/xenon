// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The version the release takes: the bump the caller asks for, the bump the
//! commits since the last tag ask for, and the arithmetic that grows one
//! version into the next.

use crate::{
    dev::{git_output, release::manifests::current_version},
    error::{AppError, AppResult}
};

/// The version numbers of a version string, zero-filled to three parts.
///
/// # Errors
///
/// Returns an error when the string carries more than three parts or a part
/// is not a number.
fn version_numbers(version: &str) -> AppResult<[u64; 3]> {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() > 3 {
        return Err(AppError::Generic {
            message: format!("cannot read the version: {version} has more than three parts")
        });
    }
    let mut numbers = [0_u64; 3];
    for (slot, part) in numbers.iter_mut().zip(&parts) {
        *slot = part.parse().map_err(|_| AppError::Generic {
            message: format!("cannot read the version: {version}")
        })?;
    }
    Ok(numbers)
}

/// The version bump the caller asked for.
#[derive(Debug, Clone)]
pub enum Bump {
    /// Derive the change from the commits since the last tag.
    Auto,
    /// Raise the patch number.
    Patch,
    /// Raise the minor number and reset the patch number.
    Minor,
    /// Raise the major number and reset the minor and patch numbers.
    Major,
    /// An exact version.
    Exact(String)
}

impl Bump {
    /// Read the bump from the command line.
    ///
    /// # Arguments
    ///
    /// * `value` — the text the caller passed.
    ///
    /// # Returns
    ///
    /// The requested bump, or an error for an unknown value.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn parse(value: &str) -> AppResult<Self> {
        match value {
            "auto" => Ok(Self::Auto),
            "patch" => Ok(Self::Patch),
            "minor" => Ok(Self::Minor),
            "major" => Ok(Self::Major),
            exact if is_exact_version(exact) => Ok(Self::Exact(exact.to_string())),
            _ => Err(AppError::Generic {
                message: format!("Unknown bump: {value}. Use patch, minor, major, or x.y.z.")
            })
        }
    }
}

/// Whether the text names an exact version: three numbers split by dots.
fn is_exact_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3 && parts.iter().all(|part| part.parse::<u64>().is_ok())
}

/// The bump the commit subjects since the last tag ask for.
///
/// A breaking change (`feat!` or a `BREAKING CHANGE` footer) raises the
/// major, a feature raises the minor, everything else raises the patch.
#[must_use]
pub fn classify_bump(subjects: &[&str]) -> Bump {
    let breaking = subjects
        .iter()
        .any(|subject| subject.starts_with("feat!") || subject.contains("BREAKING CHANGE"));
    let feature = subjects.iter().any(|subject| subject.starts_with("feat"));
    if breaking {
        Bump::Major
    } else if feature {
        Bump::Minor
    } else {
        Bump::Patch
    }
}

/// The version the nearest `v*` tag reachable from HEAD holds, `None` when
/// no tag is reachable.
///
/// The release grows the tag the current commits grew from — the one
/// `git describe` reports — never the highest tag the whole history ever
/// held: an older version line can leave higher tags behind, and growing
/// from those would jump the version across lines.
///
/// # Errors
///
/// Returns an error when git cannot be run.
pub fn tagged_version() -> AppResult<Option<String>> {
    let (described, tag) = git_output(&["describe", "--tags", "--abbrev=0"])?;
    if !described {
        return Ok(None);
    }
    let tag = tag.trim();
    if tag.is_empty() {
        return Ok(None);
    }
    Ok(Some(tag.trim_start_matches('v').to_string()))
}

/// The version to release: the bump the commits since the last tag ask for.
///
/// When the manifests already carry a version at or above the bumped tag,
/// the same bump grows the manifest version instead — a tag that lags the
/// manifests must never step the version backwards.
///
/// # Errors
///
/// Returns an error when git cannot be run or no tag exists to grow from.
pub fn auto_version() -> AppResult<String> {
    let Some(current) = tagged_version()? else {
        return Err(AppError::Generic {
            message: "no v* tag exists: pass an exact version for the first release".to_string()
        });
    };
    let (_, subjects) = git_output(&["log", &format!("v{current}..HEAD"), "--pretty=%s"])?;
    let subjects: Vec<&str> = subjects.lines().collect();
    let bump = classify_bump(&subjects);
    release_from(&current, &current_version()?, &bump)
}

/// The version the auto release takes: the bump grown from the tag the
/// commits grew from, held above the version the manifests carry — when the
/// manifests already run ahead of the tag, the same bump grows the manifest
/// version instead, so the release never steps backwards.
fn release_from(tag: &str, manifest: &str, bump: &Bump) -> AppResult<String> {
    let grown = next_version(tag, bump)?;
    if version_numbers(manifest)? >= version_numbers(&grown)? {
        return next_version(manifest, bump);
    }
    Ok(grown)
}

/// Compute the next version.
///
/// # Arguments
///
/// * `current` — the version the manifest holds now.
/// * `bump` — the requested change.
///
/// # Returns
///
/// The new version.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn next_version(current: &str, bump: &Bump) -> AppResult<String> {
    if let Bump::Exact(exact) = bump {
        return Ok(exact.clone());
    }
    let mut parts = current
        .split('.')
        .map(|part| {
            part.parse::<u64>().map_err(|_| AppError::Generic {
                message: format!("cannot read the version: {current}")
            })
        })
        .collect::<AppResult<Vec<u64>>>()?;
    if parts.len() > 3 {
        return Err(AppError::Generic {
            message: format!("cannot read the version: {current} has more than three parts")
        });
    }
    while parts.len() < 3 {
        parts.push(0);
    }
    match bump {
        Bump::Auto => {
            return Err(AppError::Generic {
                message: "auto resolves against the git tags, not the manifest".to_string()
            });
        }
        Bump::Patch => parts[2] += 1,
        Bump::Minor => {
            parts[1] += 1;
            parts[2] = 0;
        }
        Bump::Major => {
            parts[0] += 1;
            parts[1] = 0;
            parts[2] = 0;
        }
        Bump::Exact(_) => {}
    }
    Ok(format!(
        "{major}.{minor}.{patch}",
        major = parts[0],
        minor = parts[1],
        patch = parts[2]
    ))
}

#[cfg(test)]
mod tests {
    use super::{Bump, classify_bump, next_version, release_from};

    #[test]
    fn the_commits_pick_the_bump() {
        assert!(matches!(
            classify_bump(&["feat: add the release command"]),
            Bump::Minor
        ));
        assert!(matches!(
            classify_bump(&["fix: draw absent readings muted"]),
            Bump::Patch
        ));
        assert!(matches!(
            classify_bump(&["feat!: drop the old flags", "fix: small"]),
            Bump::Major
        ));
        assert!(matches!(
            classify_bump(&["fix: one", "chore: two"]),
            Bump::Patch
        ));
        assert!(matches!(classify_bump(&[]), Bump::Patch));
        assert!(matches!(
            classify_bump(&["refactor: split the panels"]),
            Bump::Patch
        ));
    }

    #[test]
    fn auto_is_a_known_bump() {
        assert!(matches!(Bump::parse("auto"), Ok(Bump::Auto)));
    }

    #[test]
    fn three_numbers_make_an_exact_version() {
        assert!(matches!(Bump::parse("1.2.3"), Ok(Bump::Exact(text)) if text == "1.2.3"));
    }

    #[test]
    fn a_version_that_is_not_three_numbers_is_refused() {
        for value in ["1.2.x", "a.b.c", "1.2", "1.2.3.4", "1..3", ""] {
            assert!(Bump::parse(value).is_err(), "{value} is not a version");
        }
    }

    #[test]
    fn the_auto_release_never_steps_the_version_back() {
        assert_eq!(
            release_from("0.7.0", "0.8.1", &Bump::Minor).unwrap(),
            "0.9.0"
        );
        assert_eq!(
            release_from("0.7.0", "0.8.0", &Bump::Patch).unwrap(),
            "0.8.1"
        );
        assert_eq!(
            release_from("1.2.0", "0.8.0", &Bump::Minor).unwrap(),
            "1.3.0"
        );
        assert_eq!(
            release_from("0.7.0", "0.2.0", &Bump::Minor).unwrap(),
            "0.8.0"
        );
    }

    #[test]
    fn a_current_version_with_four_parts_is_refused() {
        for bump in [Bump::Patch, Bump::Minor, Bump::Major] {
            assert!(
                next_version("1.2.3.4", &bump).is_err(),
                "{bump:?} must not truncate 1.2.3.4"
            );
        }
    }
}
