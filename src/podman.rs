// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Shared podman command helpers.

mod commands;
mod image;
mod secret;

pub use commands::{
    SEARCH_CONTAINER, container_env, container_exists, container_exists_async,
    container_mount_source, container_rm, container_running, container_running_async,
    container_running_checked, container_states, container_stop, container_stop_and_rm,
    model_stop_name, podman_command, podman_output, podman_output_async, podman_status_async,
    podman_stdout, podman_stdout_async, run_container_command, running_engine_container,
    server_version, server_without_checkpoint, stderr_detail, stop_search_service
};
pub use image::{
    image_digest, image_exists, image_exists_async, image_id, image_pull, image_pull_async,
    pull_image_if_missing
};
pub use secret::{secret_exists, secret_replace};

#[cfg(test)]
mod tests {
    use super::{
        commands::{names_hold, running_holds},
        stderr_detail
    };

    #[test]
    fn names_hold_matches_whole_names_only() {
        let names = b"halogen-flash\nhalogen-search\n";
        assert!(names_hold(names, "halogen-search"));
        assert!(!names_hold(names, "halogen"));
    }

    #[test]
    fn a_removing_container_does_not_count_as_running() {
        let rows = b"halogen-flash|removing\nhalogen-search|running\n";
        assert!(!running_holds(rows, "halogen-flash"));
        assert!(running_holds(rows, "halogen-search"));
    }

    #[test]
    fn stderr_detail_takes_the_first_meaningful_lines() {
        assert_eq!(
            stderr_detail("\n  Error: no device  \nmore\n"),
            "Error: no device\nmore\n"
        );
    }

    #[test]
    fn stderr_detail_is_empty_for_blank_output() {
        assert_eq!(stderr_detail("\n   \n"), "");
    }

    #[test]
    fn stderr_detail_stops_after_three_lines() {
        let detail = stderr_detail("one\ntwo\nthree\nfour\nfive");
        assert_eq!(detail, "one\ntwo\nthree\n");
    }

    #[test]
    fn stderr_detail_caps_long_lines() {
        let detail = stderr_detail(&"x".repeat(900));
        assert_eq!(detail.chars().count(), 201);
    }
}
