// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The podman commands the app runs: the calls themselves, the containers
//! they find, the ones they take down, and the Halogen service they serve.

mod invoke;
mod probe;
mod service;
mod teardown;

pub use invoke::{
    podman_command, podman_output, podman_output_async, podman_status_async, podman_stdout,
    podman_stdout_async, run_container_command, stderr_detail
};
pub use probe::{
    container_env, container_exists, container_exists_async, container_mount_source,
    container_running, container_running_async, container_running_checked, container_states
};
#[cfg(test)]
pub(super) use probe::{names_hold, running_holds};
pub use service::{
    SEARCH_CONTAINER, model_stop_name, running_engine_container, server_version,
    server_without_checkpoint, stop_search_service
};
pub use teardown::{container_rm, container_stop, container_stop_and_rm};
