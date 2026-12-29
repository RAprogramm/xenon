// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The SHA-256 check every downloaded model file passes before it is
//! installed.

use std::io::Write;

use divan::{Bencher, black_box};
use tempfile::NamedTempFile;
use xenon::hash::verify_file_sha256;

fn main() {
    divan::main();
}

/// The file sizes, in MiB.
const SIZES_MIB: [usize; 2] = [1, 8];

/// A file of `mib` MiB with a byte pattern that does not repeat per block.
fn file_of(mib: usize) -> NamedTempFile {
    let bytes: Vec<u8> = (0..mib << 20)
        .map(|index| u8::try_from((index * 31 + index / 251) % 256).unwrap_or(0))
        .collect();
    let mut file = match NamedTempFile::new() {
        Ok(file) => file,
        Err(error) => panic!("the temporary file failed to open: {error}")
    };
    if let Err(error) = file.write_all(&bytes).and_then(|()| file.flush()) {
        panic!("the temporary file failed to fill: {error}");
    }
    file
}

/// The hex digest of one file read from disk.
#[divan::bench(args = SIZES_MIB)]
fn verify_file(bencher: Bencher, mib: usize) {
    let file = file_of(mib);
    bencher.bench_local(|| verify_file_sha256(black_box(file.path())));
}
