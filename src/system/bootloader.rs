// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command that rebuilds the boot loader configuration on this machine.

/// The command that rebuilds the GRUB configuration for this distribution.
#[must_use]
pub fn grub_rebuild_cmd() -> String {
    let id = os_release_id();

    match id.as_str() {
        "ubuntu" | "debian" => {
            if which::which("update-grub").is_ok() {
                "update-grub".to_string()
            } else {
                "grub-mkconfig -o /boot/grub/grub.cfg".to_string()
            }
        }
        "fedora" | "rhel" | "centos" | "rocky" | "almalinux" => {
            "grub2-mkconfig -o /boot/grub2/grub.cfg".to_string()
        }
        "arch" => "grub-mkconfig -o /boot/grub/grub.cfg".to_string(),
        _ => {
            if which::which("update-grub").is_ok() {
                "update-grub".to_string()
            } else if which::which("grub2-mkconfig").is_ok() {
                "grub2-mkconfig -o /boot/grub2/grub.cfg".to_string()
            } else {
                "grub-mkconfig -o /boot/grub/grub.cfg".to_string()
            }
        }
    }
}

/// The distribution id from `/etc/os-release`, empty when unreadable.
fn os_release_id() -> String {
    let Ok(content) = std::fs::read_to_string("/etc/os-release") else {
        return String::new();
    };
    os_release_id_from(&content)
}

/// The distribution id inside an os-release document.
fn os_release_id_from(content: &str) -> String {
    content
        .lines()
        .find_map(|line| {
            line.strip_prefix("ID=")
                .map(|value| value.trim_matches('"').to_string())
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rebuild_command_is_never_empty() {
        assert_ne!(grub_rebuild_cmd(), "");
    }

    #[test]
    fn the_os_release_id_drops_its_quotes() {
        assert_eq!(os_release_id_from("ID=arch\n"), "arch");
    }

    #[test]
    fn the_os_release_id_is_empty_without_a_match() {
        assert_eq!(os_release_id_from("NAME=x\n"), "");
    }
}
