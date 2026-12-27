// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Server runtime — run, stop, status, use, npu serve.

mod container;
mod paths;
mod preflight;
mod probe;
mod search;
mod state;

pub mod crash_guard;
pub mod metrics;
pub mod npu_serve;
pub mod run;
pub mod status;
pub mod stop;
pub mod use_cmd;

pub use container::{resident_sidecars, stop_model};
pub use npu_serve::{serve_npu, start_server_only};
pub use paths::{
    RUN_LOGS_KEPT, STDERR_TAIL, log_dir, new_log_file, read_stderr_tail, record_launcher_stderr,
    trim_kept_recordings, trim_run_logs, voice_kept_dir, widget_dir
};
pub use preflight::{
    added_resident, check_npu_weights, check_serve_floor, check_start_preflight, stock_resident
};
pub use probe::{
    PACKAGE_READY_FLOOR, WaitEnded, package_ready_timeout, ready_timeout, server_answers,
    setup_running, wait_until_answers, wait_until_npu_answers, wait_until_serves
};
pub use run::{RunOptions, check_machine, run_model};
pub use search::search_down;
pub(crate) use search::spawn_search_when_up;
pub use state::{last_used_model, last_used_name, set_last_used_model, set_last_used_name};
pub use status::{StatusOutput, server_status};
pub use stop::{stop_all_model_containers, stop_server};
pub use use_cmd::{UseOptions, use_model};

use crate::podman::{model_stop_name, stop_search_service};
pub use crate::{
    podman::{
        SEARCH_CONTAINER, container_exists, container_exists_async, container_running,
        container_running_async, container_running_checked, server_without_checkpoint
    },
    registry::{
        running_model_key, running_model_key_async, running_model_name, running_model_name_async,
        server_running
    }
};
