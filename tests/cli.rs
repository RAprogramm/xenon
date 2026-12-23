// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Integration tests for the `xenon` command line.
//!
//! The tests run the real binary against the stand-ins in `xenon::testing`, so
//! nothing here starts a container, downloads a model, or touches the network.
//! Every test works in its own sandbox directory.

use std::{
    env::var,
    fs::{create_dir_all, read_to_string, write},
    io::Write,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Output}
};

/// The binary under test.
const XENON: &str = env!("CARGO_BIN_EXE_xenon");

/// A sandbox that holds the stand-ins, the configuration, and the state files.
struct Sandbox {
    /// The kernel-named temporary directory; the root derives from it.
    _guard: tempfile::TempDir,
    /// The sandbox root.
    root:   PathBuf
}

impl Sandbox {
    /// Create a sandbox with the stand-ins on the search path.
    fn new(name: &str) -> Self {
        let sandbox = Self::without_config(name);
        sandbox.write_config();
        sandbox
    }

    /// Create a sandbox that holds no configuration file.
    ///
    /// The directory is named by the kernel, so parallel test processes never
    /// share or collide on one sandbox.
    fn without_config(_name: &str) -> Self {
        let guard = tempfile::Builder::new()
            .prefix("xenon-test-")
            .tempdir()
            .expect("the sandbox directory");
        let root = guard.path().to_path_buf();
        create_dir_all(root.join("bin")).expect("sandbox bin");
        for program in ["podman", "curl", "pw-record", "pw-play"] {
            let link = root.join("bin").join(program);
            symlink(XENON, &link).expect("stand-in link");
        }
        create_dir_all(root.join("models")).expect("models dir");
        let sandbox = Self {
            _guard: guard,
            root
        };
        sandbox.seed_registry_cache();
        sandbox
    }

    /// Seed the upstream registry cache the binary reads.
    ///
    /// The cache carries the embedded snapshot marked as fetched now, so a
    /// command answers from it and the background refresh that a stale cache
    /// would start never reaches the network.
    fn seed_registry_cache(&self) {
        let mut registry: serde_json::Value = serde_json::from_str(include_str!(
            "../src/registry/upstream/upstream_snapshot.json"
        ))
        .expect("the embedded snapshot parses");
        registry["fetched_at"] = serde_json::Value::from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("the clock is past the epoch")
                .as_secs()
        );
        registry["npu"] = serde_json::json!([
            {
                "name": "klein",
                "repository": "peonist-ai/halogen-npu-klein",
                "gib": 1.0,
                "known": true
            }
        ]);
        let path = self
            .root
            .join("cache")
            .join("xenon")
            .join("upstream-registry.json");
        create_dir_all(path.parent().expect("the cache path has a parent")).expect("cache dir");
        write(path, registry.to_string()).expect("registry cache");
    }

    /// Write the test configuration into the machine path the CLI reads.
    fn write_config(&self) {
        let config = format!(
            "BIND_HOST=127.0.0.1\n\
             PORT=9999\n\
             MODELS_DIR={}\n\
             HALOGEN_IMAGE=ghcr.io/peonist-ai/halogen-flash-server:latest\n\
             HALOGEN_API_KEY=hl-gn-000000000000000000000000\n\
             HALOGEN_KV_SLOTS=4\n",
            self.root.join("models").display()
        );
        let path = self.root.join("config/xenon/config.env");
        create_dir_all(path.parent().expect("the config path has a parent")).expect("config dir");
        write(path, config).expect("config");
    }

    /// The path of the container state file.
    fn state_file(&self) -> PathBuf {
        self.root.join("podman-state")
    }

    /// The path of the call log.
    fn log_file(&self) -> PathBuf {
        self.root.join("podman.log")
    }

    /// Run the binary with the sandbox environment.
    fn run(&self, arguments: &[&str]) -> Output {
        self.run_with_env(arguments, &[])
    }

    /// Run the binary with the sandbox environment and the given variables.
    fn run_with_env(&self, arguments: &[&str], variables: &[(&str, &str)]) -> Output {
        let mut command = Command::new(XENON);
        command
            .args(arguments)
            .current_dir(&self.root)
            .env("PATH", self.path_value())
            .env("FAKE_PODMAN_STATE", self.state_file())
            .env("FAKE_PODMAN_LOG", self.log_file())
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("XDG_STATE_HOME", self.root.join("state"))
            .env("XDG_CACHE_HOME", self.root.join("cache"));
        for (name, value) in variables {
            command.env(name, value);
        }
        command.output().expect("xenon runs")
    }

    /// The search path value for the sandbox.
    fn path_value(&self) -> String {
        let bin = self.root.join("bin");
        let current = var("PATH").unwrap_or_default();
        format!("{}:{current}", bin.display())
    }

    /// The calls the stand-in recorded.
    fn calls(&self) -> Vec<String> {
        read_to_string(self.log_file())
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

/// The text of an output stream.
fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The test passes when the output holds the expected text.
fn holds(output: &Output, expected: &str) -> bool {
    text(output).contains(expected)
}

/// The test passes when the output does not hold the given text.
fn lacks(output: &Output, unexpected: &str) -> bool {
    !holds(output, unexpected)
}

/// The repository root of the checkout under test.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

#[test]
fn status_reports_a_stopped_server() {
    let sandbox = Sandbox::new("status");
    let output = sandbox.run(&["status"]);
    assert!(holds(&output, "not running"), "{}", text(&output));
    assert!(lacks(&output, "ready · idle"), "{}", text(&output));
    assert!(lacks(&output, "Podman"), "{}", text(&output));
}

#[test]
fn status_json_is_one_clean_document() {
    let sandbox = Sandbox::new("status-json");
    let output = sandbox.run(&["status", "--json"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains('\u{1b}'),
        "the JSON document must not carry ANSI codes: {stdout}"
    );
    let document: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("the status JSON does not parse: {error}\n{stdout}"));
    assert_eq!(
        document["schema_version"], 2,
        "the schema version is missing"
    );
    for section in ["cli", "machine", "server", "models", "warnings"] {
        assert!(
            document.get(section).is_some(),
            "the {section} section is missing: {stdout}"
        );
    }
    assert!(
        document["warnings"].is_array(),
        "the warnings must be an array: {stdout}"
    );
    assert!(
        document["server"]["running"].is_boolean(),
        "the server state must be a boolean: {stdout}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("schema_version"),
        "the document belongs to stdout alone, the diagnostics stay on stderr: {stderr}"
    );
}

#[test]
fn init_lists_the_machine_requirements() {
    let sandbox = Sandbox::new("init");
    let output = sandbox.run(&["init"]);
    assert!(holds(&output, "Xenon — the machine"), "{}", text(&output));
    assert!(holds(&output, "podman"), "{}", text(&output));
    assert!(holds(&output, "Processor"), "{}", text(&output));
}

#[test]
fn model_list_shows_the_main_models() {
    let sandbox = Sandbox::new("models");
    let output = sandbox.run(&["model", "list"]);
    assert!(holds(&output, "qwen"), "{}", text(&output));
    assert!(holds(&output, "MODEL"), "{}", text(&output));
}

#[test]
fn model_list_names_only_prints_the_keys() {
    let sandbox = Sandbox::new("model-names");
    let output = sandbox.run(&["model", "list", "--names-only"]);
    assert!(holds(&output, "qwen"), "{}", text(&output));
    assert!(lacks(&output, "MODEL"), "{}", text(&output));
}

#[test]
fn integrations_status_lists_the_tools() {
    let sandbox = Sandbox::new("integrations");
    let output = sandbox.run(&["integrations", "status"]);
    assert!(holds(&output, "Integrations —"), "{}", text(&output));
    assert!(holds(&output, "Claude Code"), "{}", text(&output));
}

#[test]
fn the_hook_answers_a_command_prompt() {
    let sandbox = Sandbox::new("hook");
    let mut child = Command::new(XENON)
        .args(["hook", "claude"])
        .current_dir(&sandbox.root)
        .env("PATH", sandbox.path_value())
        .env("XDG_CONFIG_HOME", sandbox.root.join("config"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("hook starts");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(br#"{"prompt":"/xenon status"}"#)
        .expect("prompt");
    let output = child.wait_with_output().expect("hook ends");
    let answer = String::from_utf8_lossy(&output.stdout);
    assert!(answer.contains("\"decision\":\"block\""), "{answer}");
    assert!(answer.contains("not running"), "{answer}");
}

#[test]
fn the_hook_leaves_an_ordinary_prompt_alone() {
    let sandbox = Sandbox::new("hook-plain");
    let mut child = Command::new(XENON)
        .args(["hook", "claude"])
        .current_dir(&sandbox.root)
        .env("PATH", sandbox.path_value())
        .env("XDG_CONFIG_HOME", sandbox.root.join("config"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("hook starts");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(br#"{"prompt":"hello"}"#)
        .expect("prompt");
    let output = child.wait_with_output().expect("hook ends");
    assert!(output.stdout.is_empty(), "{}", text(&output));
}

#[test]
fn stop_reports_the_stopped_server() {
    let sandbox = Sandbox::new("stop");
    write(sandbox.state_file(), "halogen-flash running -\n").expect("state");
    let output = sandbox.run(&["stop"]);
    assert!(holds(&output, "Server stopped"), "{}", text(&output));
    assert!(
        sandbox.calls().iter().any(|call| call.contains("stop")),
        "{:?}",
        sandbox.calls()
    );
}

#[test]
fn stop_clears_the_search_service_before_the_model() {
    let sandbox = Sandbox::new("stop-search");
    write(
        sandbox.state_file(),
        "halogen-flash running -\nhalogen-search running -\n"
    )
    .expect("state");
    let output = sandbox.run(&["stop"]);
    assert!(
        holds(&output, "Stopping the search service"),
        "{}",
        text(&output)
    );
    let calls = sandbox.calls();
    let search = calls
        .iter()
        .position(|call| call.contains("halogen-search"))
        .unwrap_or_else(|| panic!("the search service was not touched: {calls:?}"));
    let model = calls
        .iter()
        .position(|call| call.contains("halogen-flash"))
        .unwrap_or_else(|| panic!("the model was not touched: {calls:?}"));
    assert!(
        search < model,
        "the search service must go first: {calls:?}"
    );
}

#[test]
fn a_start_clears_the_search_sidecar_a_power_off_left_behind() {
    let sandbox = Sandbox::new("start-stale-pair");
    write(
        sandbox.state_file(),
        "halogen-flash exited -\nhalogen-search exited -\n"
    )
    .expect("state");
    create_dir_all(sandbox.root.join("qwen27b")).expect("model dir");
    sandbox.run_with_env(
        &["model", "use", "qwen27b"],
        &[("XENON_SKIP_PREFLIGHT", "1")]
    );
    let calls = sandbox.calls();
    let refused = calls
        .iter()
        .filter(|call| call.contains("rm -f halogen-flash"))
        .count();
    assert!(
        refused >= 2,
        "the engine removal is refused once, then retried: {calls:?}"
    );
    let search = calls
        .iter()
        .position(|call| call.contains("rm -f halogen-search"))
        .unwrap_or_else(|| panic!("the search sidecar was not removed: {calls:?}"));
    let retried = calls
        .iter()
        .rposition(|call| call.contains("rm -f halogen-flash"))
        .unwrap_or_else(|| panic!("the engine removal never retried: {calls:?}"));
    assert!(
        search < retried,
        "the search sidecar must go before the engine is removed again: {calls:?}"
    );
    let state = read_to_string(sandbox.state_file()).unwrap_or_default();
    assert!(!state.contains("halogen-search"), "{state}");
    assert!(
        state.contains("halogen-flash running"),
        "the engine starts once the pair is cleared: {state}"
    );
}

#[test]
fn the_first_run_writes_the_machine_configuration() {
    let sandbox = Sandbox::without_config("first-run");
    let machine_config = sandbox.root.join("config/xenon/config.env");
    let output = sandbox.run(&["status"]);
    assert!(holds(&output, "The settings are in"), "{}", text(&output));
    assert!(machine_config.is_file(), "the machine config is missing");
    assert!(
        !sandbox.root.join("config.env").exists(),
        "the working directory must stay clean"
    );
    let content = read_to_string(&machine_config).expect("machine config");
    assert!(content.contains("HALOGEN_API_KEY="), "{content}");
    assert!(content.contains("PORT=8731"), "{content}");
}

#[test]
fn the_machine_configuration_carries_the_environment() {
    let sandbox = Sandbox::without_config("first-run-env");
    let machine_config = sandbox.root.join("config/xenon/config.env");
    sandbox.run_with_env(&["status"], &[("PORT", "9911")]);
    let content = read_to_string(&machine_config).expect("machine config");
    assert!(content.contains("PORT=9911"), "{content}");
}

#[test]
fn the_second_run_keeps_the_machine_configuration() {
    let sandbox = Sandbox::without_config("second-run");
    let machine_config = sandbox.root.join("config/xenon/config.env");
    sandbox.run(&["status"]);
    let first = read_to_string(&machine_config).expect("machine config");
    let output = sandbox.run(&["status"]);
    assert!(lacks(&output, "The settings are in"), "{}", text(&output));
    let second = read_to_string(&machine_config).expect("machine config");
    assert_eq!(first, second);
}

#[test]
fn the_system_command_reports_the_machine_and_the_requirements() {
    let sandbox = Sandbox::new("system");
    let output = sandbox.run(&["system"]);
    assert!(holds(&output, "Machine"), "{}", text(&output));
    assert!(holds(&output, "Processor"), "{}", text(&output));
    assert!(holds(&output, "Memory"), "{}", text(&output));
    assert!(holds(&output, "Runtime"), "{}", text(&output));
    assert!(holds(&output, "Kernel"), "{}", text(&output));
}

#[test]
fn the_model_list_does_not_claim_a_running_model() {
    let sandbox = Sandbox::new("model-running");
    let output = sandbox.run(&["model", "list"]);
    assert!(holds(&output, "qwen"), "{}", text(&output));
    assert!(lacks(&output, "RUNNING"), "{}", text(&output));
}

#[test]
fn the_readme_table_matches_the_command_files() {
    let output = Command::new(XENON)
        .args(["dev", "readme", "--check"])
        .current_dir(repo_root())
        .output()
        .expect("xenon runs");
    assert!(
        holds(&output, "The command table in README.md is in place"),
        "{}",
        text(&output)
    );
}

#[test]
fn the_version_bump_is_computed_from_the_current_version() {
    let current = "1.2.3";
    let patch = xenon::dev::release::next_version(current, &xenon::dev::release::Bump::Patch)
        .expect("patch bump");
    let minor = xenon::dev::release::next_version(current, &xenon::dev::release::Bump::Minor)
        .expect("minor bump");
    let major = xenon::dev::release::next_version(current, &xenon::dev::release::Bump::Major)
        .expect("major bump");
    assert_eq!(patch, "1.2.4");
    assert_eq!(minor, "1.3.0");
    assert_eq!(major, "2.0.0");
}

#[test]
fn an_unknown_version_bump_is_rejected() {
    let result = xenon::dev::release::Bump::parse("nonsense");
    assert!(result.is_err());
}

#[test]
fn upgrade_pulls_the_image_before_it_stops_the_models() {
    let sandbox = Sandbox::new("upgrade-order");
    write(sandbox.state_file(), "halogen-flash running -\n").expect("state");
    let output = sandbox.run(&["upgrade", "--engine", "--image", "latest", "--yes"]);
    assert!(holds(&output, "runs now"), "{}", text(&output));
    let calls = sandbox.calls();
    let pull = calls.iter().position(|call| call.contains(" pull "));
    let stop = calls.iter().position(|call| call.contains(" stop "));
    let pull = pull.unwrap_or_else(|| panic!("the image is pulled: {calls:?}"));
    let stop = stop.unwrap_or_else(|| panic!("the models are stopped: {calls:?}"));
    assert!(
        pull < stop,
        "the pull runs while the models serve: {calls:?}"
    );
}
