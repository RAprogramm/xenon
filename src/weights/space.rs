// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The room check a download passes before it starts: the bytes the
//! download needs against the bytes the filesystem that holds the weights
//! folder has free.

use std::{
    ffi::CString,
    mem::zeroed,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::from_mut
};

use crate::{
    error::{AppError, AppResult},
    weights::gibibytes_f64
};

/// The decision of the room check: whether the bytes a download needs fit
/// the bytes the filesystem holds free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    /// The free bytes cover what the download needs.
    Fits,
    /// The download needs more bytes than the filesystem holds free.
    Short {
        /// The bytes the download needs.
        needed: u64,
        /// The bytes the filesystem holds free.
        free:   u64
    }
}

/// Decide whether a download of `needed` bytes fits `free` bytes.
#[must_use]
pub const fn room_check(needed: u64, free: u64) -> Room {
    if free >= needed {
        Room::Fits
    } else {
        Room::Short {
            needed,
            free
        }
    }
}

/// The one line the refusal names: the bytes the download needs and the
/// bytes the filesystem holds free.
#[must_use]
pub fn refusal(needed: u64, free: u64, place: &Path) -> String {
    format!(
        "Not enough disk space: the download needs ~{need} GiB, {place} has ~{free} GiB free.",
        need = gib(needed),
        place = place.display(),
        free = gib(free)
    )
}

/// The bytes free on the filesystem that holds `path`, and the folder the
/// read walked to.
///
/// The read walks up from `path` to the first folder that exists, so a
/// folder the download has not created yet still names its filesystem.
///
/// # Errors
///
/// Returns an error when no folder exists from `path` upwards, or when
/// the filesystem cannot report its free space.
///
/// # Notes
///
/// - SAFETY: `statvfs` is a plain-C aggregate, so an all-zero value is a valid
///   initial state, and the call only fills it from the given path.
/// - SAFETY: the path is a NUL-terminated C string and the pointer comes from a
///   mutable reference that outlives the call.
pub fn free_space(path: &Path) -> AppResult<(u64, PathBuf)> {
    let place = path
        .ancestors()
        .find(|ancestor| ancestor.exists())
        .ok_or_else(|| AppError::Generic {
            message: format!("no folder exists from {} upwards", path.display())
        })?
        .to_path_buf();
    let target = CString::new(place.as_os_str().as_bytes()).map_err(|_| AppError::Generic {
        message: format!(
            "the folder {} cannot be read by the system",
            place.display()
        )
    })?;
    let mut stats = unsafe { zeroed::<libc::statvfs>() };
    let result = unsafe { libc::statvfs(target.as_ptr(), from_mut(&mut stats)) };
    if result != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok((stats.f_bavail * stats.f_frsize, place))
}

/// The size as a message reads it: whole gibibytes when the size is large
/// enough, one decimal when it is small.
fn gib(bytes: u64) -> String {
    let gib = gibibytes_f64(bytes);
    if gib >= 1.0 {
        format!("{gib:.0}")
    } else {
        format!("{gib:.1}")
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// The bytes in one gibibyte.
    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn a_full_disk_refuses_naming_both_figures() {
        let room = room_check(110 * GIB, 30 * GIB);
        match room {
            Room::Short {
                needed,
                free
            } => {
                assert_eq!(needed, 110 * GIB);
                assert_eq!(free, 30 * GIB);
            }
            Room::Fits => panic!("a full disk must refuse")
        }
        let line = refusal(110 * GIB, 30 * GIB, Path::new("/home/ra/models/halogen"));
        assert!(line.contains("110"), "{line}");
        assert!(line.contains("30"), "{line}");
    }

    #[test]
    fn a_roomy_disk_proceeds() {
        assert_eq!(room_check(110 * GIB, 300 * GIB), Room::Fits);
        assert_eq!(room_check(110 * GIB, 110 * GIB), Room::Fits);
    }

    #[test]
    fn the_reader_reads_the_free_bytes_of_a_folder() {
        let dir = tempfile::Builder::new()
            .prefix("xenon-space-")
            .tempdir()
            .expect("the fixture folder");
        let (free, place) = free_space(dir.path()).expect("the free space");
        assert!(free > 0, "{free}");
        assert_eq!(place, dir.path());
    }
}
