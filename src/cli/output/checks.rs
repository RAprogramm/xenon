// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Environment checks the commands require before they run.

/// Check if a command exists.
///
/// # Arguments
///
/// * `cmd` — the name of the command.
///
/// # Returns
///
/// `true` when the command is on the search path.
#[must_use]
pub fn have(cmd: &str) -> bool {
    which::which(cmd).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_have() {
        assert!(have("sh"));
        assert!(!have("this_command_definitely_does_not_exist_12345"));
    }
}
