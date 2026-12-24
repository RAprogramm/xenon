// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! One artifact this machine holds and does not use, and the reason it does.

use std::path::PathBuf;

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
