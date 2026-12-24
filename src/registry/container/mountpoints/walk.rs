// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The syscall walk that makes a nested mountpoint under a read-only bind.
//!
//! A read-only bind covers its subtree, so a nested mount below it needs the
//! host path first. The walk opens the bind source and creates one segment at
//! a time through descriptors, never resolving a symlink.

use std::{
    ffi::{CStr, CString, OsStr},
    io::{self, ErrorKind},
    mem::{replace, zeroed},
    os::unix::ffi::OsStrExt,
    path::Path
};

use crate::error::{AppError, AppResult};

/// Create the segments under an open anchor, never following a symlink.
///
/// Every step opens the next segment with `O_NOFOLLOW` relative to the
/// descriptor of the step before, so a symlink planted between the check and
/// the creation redirects nothing: the call fails instead.
///
/// # Safety
///
/// The raw calls are the anchor `open` — it takes a NUL-terminated C string
/// the function builds itself and hands the descriptor to the [`Fd`] guard —
/// and, inside the step helpers, `fstatat`, `mkdirat` and `openat` on that
/// descriptor, each described in their own contracts. The entry is typed
/// before anything opens, so a symlink never resolves.
///
/// # Arguments
///
/// * `anchor` — the directory the walk starts from.
/// * `segments` — the names to create or verify, in order.
/// * `directory` — whether the final segment is a directory.
///
/// # Errors
///
/// Returns an error when a segment is a symlink, the wrong type, or the
/// system refuses the creation.
///
/// # Notes
///
/// - SAFETY: the path is a NUL-terminated C string; the descriptor this call
///   returns is owned by the guard that closes it on every way out.
pub(super) fn walk_anchored(anchor: &Path, segments: &[&OsStr], directory: bool) -> AppResult<()> {
    let anchor = CString::new(anchor.as_os_str().as_bytes()).map_err(|_| AppError::Generic {
        message: format!(
            "Cannot prepare {}: the path holds a NUL byte.",
            anchor.display()
        )
    })?;
    let mut fd = Fd(unsafe {
        libc::open(
            anchor.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC
        )
    });
    if fd.0 < 0 {
        return Err(AppError::Generic {
            message: format!(
                "Cannot prepare {}: the bind source is unreadable.",
                anchor.to_string_lossy()
            )
        });
    }
    let last = segments.len() - 1;
    for (index, segment) in segments.iter().enumerate() {
        let name = CString::new(segment.as_bytes()).map_err(|_| AppError::Generic {
            message: "Cannot prepare the mountpoint: a segment holds a NUL byte.".to_string()
        })?;
        let wants_dir = index != last || directory;
        if wants_dir {
            step_directory(&mut fd, &name, &anchor, segment)?;
        } else {
            step_file(&fd, &name, &anchor, segment)?;
        }
    }
    Ok(())
}

/// Open or create one directory segment under the anchor descriptor.
///
/// # Safety
///
/// The caller owns the anchor descriptor and keeps it open for the call; the
/// segment name is a NUL-terminated C string the walk built itself. The raw
/// calls are three: `fstatat` fills the plain-C `stat` aggregate the function
/// zeroed, `mkdirat` creates the entry beside the anchor with mode `0o755`,
/// and the final `openat` only reads through a descriptor the [`Fd`] guard
/// owns. The entry is typed by `fstatat` before anything is opened, so a
/// symlink never resolves.
fn step_directory(fd: &mut Fd, name: &CStr, anchor: &CStr, segment: &OsStr) -> AppResult<()> {
    let mut stat: libc::stat = unsafe { zeroed() };
    let seen = unsafe {
        libc::fstatat(
            fd.0,
            name.as_ptr(),
            &raw mut stat,
            libc::AT_SYMLINK_NOFOLLOW
        )
    };
    if seen != 0 {
        if io::Error::last_os_error().kind() != ErrorKind::NotFound {
            return Err(segment_error(
                anchor,
                segment,
                "the system refused the creation"
            ));
        }
        let made = unsafe { libc::mkdirat(fd.0, name.as_ptr(), 0o755) };
        if made != 0 {
            return Err(segment_error(
                anchor,
                segment,
                "the system refused the creation"
            ));
        }
    } else if (stat.st_mode & libc::S_IFMT) == libc::S_IFLNK {
        return Err(segment_error(anchor, segment, "a symlink blocks the path"));
    } else if (stat.st_mode & libc::S_IFMT) != libc::S_IFDIR {
        return Err(segment_error(anchor, segment, "a file blocks the path"));
    }
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let next = unsafe { libc::openat(fd.0, name.as_ptr(), flags) };
    if next < 0 {
        return Err(segment_error(
            anchor,
            segment,
            "the system refused the creation"
        ));
    }
    drop(Fd(replace(&mut fd.0, next)));
    Ok(())
}

/// Open one file segment under the anchor descriptor, never overwriting.
///
/// # Safety
///
/// The caller owns the anchor descriptor and keeps it open for the call; the
/// segment name is a NUL-terminated C string the walk built itself. The raw
/// calls are two: `fstatat` fills the plain-C `stat` aggregate the function
/// zeroed, and the exclusive `openat` creates the file with mode `0o600` only
/// after `fstatat` reported the entry missing.
fn step_file(fd: &Fd, name: &CStr, anchor: &CStr, segment: &OsStr) -> AppResult<()> {
    let mut stat: libc::stat = unsafe { zeroed() };
    let seen = unsafe {
        libc::fstatat(
            fd.0,
            name.as_ptr(),
            &raw mut stat,
            libc::AT_SYMLINK_NOFOLLOW
        )
    };
    if seen == 0 {
        if (stat.st_mode & libc::S_IFMT) == libc::S_IFLNK {
            return Err(segment_error(anchor, segment, "a symlink blocks the path"));
        }
        if (stat.st_mode & libc::S_IFMT) == libc::S_IFDIR {
            return Err(segment_error(
                anchor,
                segment,
                "a directory blocks the path"
            ));
        }
        return Ok(());
    }
    if io::Error::last_os_error().kind() != ErrorKind::NotFound {
        return Err(segment_error(
            anchor,
            segment,
            "the system refused the creation"
        ));
    }
    let flags = libc::O_WRONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_CREAT | libc::O_EXCL;
    let created = unsafe { libc::openat(fd.0, name.as_ptr(), flags, 0o600) };
    if created < 0 {
        return Err(segment_error(
            anchor,
            segment,
            "the system refused the creation"
        ));
    }
    drop(Fd(created));
    Ok(())
}

/// The refusal for one segment of the mountpoint path.
pub(super) fn segment_error(anchor: &CStr, segment: &OsStr, reason: &str) -> AppError {
    AppError::Generic {
        message: format!(
            "Cannot prepare {}/{}: {reason}.",
            anchor.to_string_lossy(),
            segment.to_string_lossy()
        )
    }
}

/// A descriptor the drop closes, so no walk step leaks one.
///
/// # Safety
///
/// The wrapped descriptor is owned from the moment the guard is built — every
/// producer stores the result of exactly one `open` or `openat` call — so the
/// one `close` in the drop is exclusive and runs once.
struct Fd(i32);

impl Drop for Fd {
    fn drop(&mut self) {
        unsafe { libc::close(self.0) };
    }
}
