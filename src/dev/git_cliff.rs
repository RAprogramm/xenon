// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The git-cliff binary, fetched when the machine does not have it.
//!
//! The changelog is rebuilt with git-cliff, so the release is pinned here and
//! the archive is checked against the checksum the release publishes. The
//! binary lands in the cache folder and is used from there.

use crate::error::{AppError, AppResult};
use sha2::{Digest, Sha512};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The pinned git-cliff release.
const VERSION: &str = "2.14.2";

/// The folder the fetched release lives in.
fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("hfs")
        .join("git-cliff")
        .join(VERSION)
}

/// The archive that holds the binary for this machine.
fn archive_name() -> AppResult<String> {
    let system = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(target_os = "linux") {
        "unknown-linux-gnu"
    } else {
        return Err(AppError::Generic {
            message: format!(
                "git-cliff is not fetched automatically on {} — install it and put it on the path",
                std::env::consts::OS
            ),
        });
    };

    let architecture = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else {
        return Err(AppError::Generic {
            message: format!(
                "git-cliff is not fetched automatically on {} — install it and put it on the path",
                std::env::consts::ARCH
            ),
        });
    };

    Ok(format!(
        "git-cliff-{VERSION}-{architecture}-{system}.tar.gz"
    ))
}

/// The release URL of a file.
fn release_url(file: &str) -> String {
    format!("https://github.com/orhun/git-cliff/releases/download/v{VERSION}/{file}")
}

/// The program on the search path.
fn find_on_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(program))
        .find(|candidate| candidate.is_file())
}

/// The client the release is fetched through.
///
/// The client is a blocking one, so it works the same from a command that
/// waits for the answer and from one that runs inside the async runtime.
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(300)))
        .build()
        .into()
}

/// The checksum the release publishes for the archive.
fn published_checksum(archive: &str) -> AppResult<String> {
    let mut response = agent()
        .get(release_url(&format!("{archive}.sha512")))
        .call()
        .map_err(|error| AppError::Generic {
            message: format!("cannot fetch the checksum of {archive}: {error}"),
        })?;

    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| AppError::Generic {
            message: format!("cannot read the checksum of {archive}: {error}"),
        })?;

    text.split_whitespace()
        .next()
        .map(str::to_string)
        .ok_or_else(|| AppError::Generic {
            message: format!("the release publishes no checksum for {archive}"),
        })
}

/// The checksum of the downloaded archive.
fn archive_checksum(path: &Path) -> AppResult<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha512::new();
    let mut buffer = [0_u8; 16_384];

    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }

    let digest = hasher.finalize();
    let mut checksum = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let pair = format!("{byte:02x}");
        checksum.push_str(&pair);
    }
    Ok(checksum)
}

/// Download the release and check it against the published checksum.
fn download(archive: &str, target: &Path) -> AppResult<()> {
    let expected = published_checksum(archive)?;

    let mut response =
        agent()
            .get(release_url(archive))
            .call()
            .map_err(|error| AppError::Generic {
                message: format!("cannot fetch {archive}: {error}"),
            })?;

    let mut reader = response.body_mut().as_reader();
    let mut file = std::fs::File::create(target)?;
    std::io::copy(&mut reader, &mut file).map_err(|error| AppError::Generic {
        message: format!("cannot write {archive}: {error}"),
    })?;
    drop(file);

    let actual = archive_checksum(target)?;
    if actual != expected {
        let _ = std::fs::remove_file(target);
        return Err(AppError::Generic {
            message: format!("{archive} does not match the published checksum"),
        });
    }

    Ok(())
}

/// Unpack the archive and keep the binary it holds.
///
/// The release unpacks into a folder named after the version, and the binary
/// sits in it.
fn unpack(archive: &Path, directory: &Path) -> AppResult<PathBuf> {
    let file = std::fs::File::open(archive)?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tarball = tar::Archive::new(decoder);
    tarball.unpack(directory)?;

    let binary = directory
        .join(format!("git-cliff-{VERSION}"))
        .join("git-cliff");
    if !binary.is_file() {
        return Err(AppError::Generic {
            message: "the release holds no git-cliff binary".to_string(),
        });
    }

    Ok(binary)
}

/// Fetch the pinned release into the cache folder.
fn fetch() -> AppResult<PathBuf> {
    let archive = archive_name()?;
    let directory = cache_dir();
    std::fs::create_dir_all(&directory)?;

    let downloaded = directory.join(&archive);
    println!("Fetching git-cliff {VERSION}...");
    download(&archive, &downloaded)?;

    let binary = unpack(&downloaded, &directory)?;
    let target = directory.join("git-cliff");
    std::fs::rename(&binary, &target)?;
    let _ = std::fs::remove_file(&downloaded);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))?;
    }

    println!("git-cliff {VERSION} is ready: {}", target.display());
    Ok(target)
}

/// The program that rebuilds the changelog.
///
/// # Errors
///
/// Returns an error when the program cannot be found or fetched.
pub fn program() -> AppResult<PathBuf> {
    if let Some(path) = find_on_path("git-cliff") {
        return Ok(path);
    }

    let cached = cache_dir().join("git-cliff");
    if cached.is_file() {
        return Ok(cached);
    }

    fetch()
}
