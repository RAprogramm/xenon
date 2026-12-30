// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Integration tests for the `xenon` command line.
//!
//! The tests run the real binary against the stand-ins in `xenon::testing`, so
//! nothing here starts a container, downloads a model, or touches the network.
//! Every test works in its own sandbox directory.

use std::{
    env::var,
    fs::{
        Permissions, create_dir_all, read, read_to_string, remove_dir_all, set_permissions, write
    },
    io::Write,
    net::TcpListener,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::{Command, Output}
};

use xenon::weights::{CHECKPOINT_FILE_V2, NGRAM_FILE, TOKENIZER_REQUIRED};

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
    ///
    /// The desktop notices stay off: a piped run reaches the real session
    /// bus, and a suite of failure-path tests would raise a popup per case.
    fn run_with_env(&self, arguments: &[&str], variables: &[(&str, &str)]) -> Output {
        let mut command = Command::new(XENON);
        command
            .args(arguments)
            .current_dir(&self.root)
            .env("PATH", self.path_value())
            .env("FAKE_PODMAN_STATE", self.state_file())
            .env("FAKE_PODMAN_LOG", self.log_file())
            .env("HALOGEN_NOTIFY", "0")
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

/// Every cell of the report table: the lines between the header rule and the
/// closing rule, split on the cell separator.
///
/// The table is the only place the report states values, so a dash placeholder
/// is looked for in the cells and nowhere else: a line under the table is prose
/// and carries its own dashes.
fn report_cells(output: &Output) -> Vec<String> {
    let mut cells = Vec::new();
    let mut inside = false;
    for line in text(output).lines() {
        let line = line.trim();
        if line.starts_with("╞") {
            inside = true;
            continue;
        }
        if line.starts_with("└") {
            break;
        }
        if inside && line.starts_with('│') {
            cells.extend(
                line.trim_matches('│')
                    .split('┆')
                    .map(|cell| cell.trim().to_string())
            );
        }
    }
    cells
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
    assert!(holds(&output, "Qwen3.8-Flash-Next"), "{}", text(&output));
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
        .env("HALOGEN_NOTIFY", "0")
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
        .env("HALOGEN_NOTIFY", "0")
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
fn stop_names_the_stopped_model_with_the_catalog_label() {
    let sandbox = Sandbox::new("stop-catalog-label");
    write(sandbox.state_file(), "halogen-inkling running -\n").expect("state");
    let output = sandbox.run(&["stop"]);
    assert!(
        holds(&output, "Stopping Inkling-2-Mini..."),
        "{}",
        text(&output)
    );
}

#[test]
fn stop_lists_every_model_with_its_catalog_label() {
    let sandbox = Sandbox::new("stop-catalog-list");
    let output = sandbox.run(&["stop"]);
    let rendered = text(&output);
    assert!(
        holds(&output, "No running Halogen Flash found (models:"),
        "{rendered}"
    );
    assert!(
        holds(&output, "Inkling-2-Mini"),
        "the model list must carry the catalog label: {rendered}"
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
    assert!(holds(&output, "Qwen3.8-Flash-Next"), "{}", text(&output));
    assert!(lacks(&output, "RUNNING"), "{}", text(&output));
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

/// The JSON document on stdout, with the no-ANSI rule the scripts read by.
fn json_doc(output: &Output) -> serde_json::Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains('\u{1b}'),
        "the JSON document must not carry ANSI codes: {stdout}"
    );
    serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("the JSON does not parse: {error}\n{stdout}"))
}

#[test]
fn model_list_json_is_one_clean_document() {
    let sandbox = Sandbox::new("model-list-json");
    let output = sandbox.run(&["model", "list", "--json"]);
    let document = json_doc(&output);
    assert!(
        document["items"].is_array(),
        "the items are an array: {document}"
    );
    assert_eq!(document["total"], 5, "the five registry models: {document}");
    let first = &document["items"][0];
    for key in [
        "name",
        "group",
        "status",
        "last_used",
        "size",
        "location",
        "details"
    ] {
        assert!(first.get(key).is_some(), "the item carries {key}: {first}");
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("\"items\""),
        "the document belongs to stdout alone: {stderr}"
    );
}

#[test]
fn model_list_json_limit_cuts_the_items_and_keeps_the_total() {
    let sandbox = Sandbox::new("model-list-limit");
    let output = sandbox.run(&["model", "list", "--json", "--limit", "1"]);
    let document = json_doc(&output);
    assert_eq!(
        document["items"].as_array().map_or(0, Vec::len),
        1,
        "one item after the limit: {document}"
    );
    assert_eq!(
        document["total"], 5,
        "the total still counts the whole list: {document}"
    );
}

#[test]
fn model_list_json_fields_keep_only_the_named_keys() {
    let sandbox = Sandbox::new("model-list-fields");
    let output = sandbox.run(&["model", "list", "--json", "--fields", "name,status"]);
    let document = json_doc(&output);
    for item in document["items"]
        .as_array()
        .expect("the items are an array")
    {
        let keys: Vec<&String> = item
            .as_object()
            .expect("the item is an object")
            .keys()
            .collect();
        assert_eq!(
            keys,
            vec!["name", "status"],
            "the cut keeps the asked keys: {item}"
        );
    }
}

#[test]
fn model_list_json_refuses_an_unknown_field_with_the_valid_ones() {
    let sandbox = Sandbox::new("model-list-bad-field");
    let output = sandbox.run(&["model", "list", "--json", "--fields", "bogus"]);
    assert!(
        !output.status.success(),
        "the unknown field fails the command"
    );
    let document = json_doc(&output);
    assert_eq!(
        document["error"]["code"],
        serde_json::json!("invalid_argument"),
        "the failure carries its code: {document}"
    );
    let message = document["error"]["message"]
        .as_str()
        .expect("the message is a string");
    assert!(
        message.contains("bogus"),
        "the error names the field: {message}"
    );
    assert!(
        message.contains("name, group, status, last_used, size, location, details"),
        "the error lists the valid fields: {message}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("schema_version"),
        "the document belongs to stdout alone: {stderr}"
    );
}

#[test]
fn a_failure_exits_with_the_code_of_its_class() {
    let sandbox = Sandbox::new("exit-codes");
    let cases: [(&[&str], i32); 4] = [
        (&["config", "get", "PORTT"], 3),
        (&["model", "list", "--json", "--fields", "bogus"], 3),
        (&["model", "use", "qwen4-355"], 4),
        (&["search", "test"], 5)
    ];
    for (arguments, code) in cases {
        let output = sandbox.run(arguments);
        assert_eq!(
            output.status.code(),
            Some(code),
            "{arguments:?} exits with the code of its class: {}",
            text(&output)
        );
    }
}

#[test]
fn a_sandboxed_failure_raises_no_desktop_notice() {
    let sandbox = Sandbox::new("notify-silence");
    let output = sandbox.run(&["model", "use", "qwen4-355"]);
    assert_ne!(output.status.code(), Some(0), "{}", text(&output));
    let state = sandbox.root.join("config/xenon/state.env");
    let recorded = read_to_string(&state).unwrap_or_default();
    assert!(
        !recorded.contains("NOTIFIED_ERROR"),
        "the sandbox must stay off the desktop bus: {recorded}"
    );
}

#[test]
fn a_misspelled_model_names_the_model_it_meant() {
    let sandbox = Sandbox::new("near-miss");
    let output = sandbox.run(&["model", "use", "qwen4-355"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Try: `xenon model use qwen4-35b`"),
        "the failure names the near miss: {stderr}"
    );
    assert!(
        output.stdout.is_empty(),
        "a failure leaves nothing on stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn the_limit_without_json_is_refused() {
    let sandbox = Sandbox::new("model-limit-needs-json");
    let output = sandbox.run(&["model", "list", "--limit", "1"]);
    assert!(
        !output.status.success(),
        "the limit names the json mode it cuts"
    );
    assert!(
        holds(&output, "--json"),
        "the error points at --json: {}",
        text(&output)
    );
}

/// A model folder on disk with one file inside it, the folder a removal takes
/// away.
fn seed_model_folder(sandbox: &Sandbox) -> PathBuf {
    let dir = sandbox.root.join("qwen4-35b");
    create_dir_all(&dir).expect("the model folder");
    write(dir.join("qwen4-35b-a3b-ht4.hgn"), b"weights").expect("the model file");
    dir
}

/// The standard error of a run, on its own.
fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

/// The standard output of a run, on its own.
fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn an_install_that_would_ask_refuses_a_pipe() {
    let sandbox = Sandbox::new("install-pipe");
    let output = sandbox.run(&["model", "install", "qwen4-35b"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the install exits with the code of its class: {}",
        text(&output)
    );
    assert!(
        stdout_of(&output).is_empty(),
        "the question and the failure stay off stdout: {}",
        stdout_of(&output)
    );
    let stderr = stderr_of(&output);
    assert!(
        stderr.contains("Proceed?"),
        "the failure names the question: {stderr}"
    );
    assert!(
        stderr.contains("--yes"),
        "the failure names the flag: {stderr}"
    );
    assert!(
        sandbox.calls().is_empty(),
        "the refused install ran nothing: {:?}",
        sandbox.calls()
    );
    assert!(
        !sandbox.root.join("qwen4-35b").exists(),
        "the refused install created no folder"
    );
}

#[test]
fn the_no_input_flag_refuses_the_questions() {
    let sandbox = Sandbox::new("install-no-input");
    let output = sandbox.run(&["model", "install", "qwen4-35b", "--no-input"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the flag refuses, it is not a usage error: {}",
        text(&output)
    );
    assert!(
        stderr_of(&output).contains("--yes"),
        "the failure names the flag: {}",
        stderr_of(&output)
    );
    assert!(
        sandbox.calls().is_empty(),
        "the refused install ran nothing: {:?}",
        sandbox.calls()
    );
}

#[test]
fn a_removal_that_would_ask_keeps_the_files() {
    let sandbox = Sandbox::new("remove-pipe");
    let dir = seed_model_folder(&sandbox);
    let output = sandbox.run(&["model", "remove", "qwen4-35b"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the removal exits with the code of its class: {}",
        text(&output)
    );
    assert!(
        dir.join("qwen4-35b-a3b-ht4.hgn").exists(),
        "the refused removal deleted nothing"
    );
    assert!(
        !stdout_of(&output).contains("Confirm deletion"),
        "the question is not on stdout: {}",
        stdout_of(&output)
    );
}

#[test]
fn yes_lets_the_removal_through() {
    let sandbox = Sandbox::new("remove-yes");
    let dir = seed_model_folder(&sandbox);
    let output = sandbox.run(&["model", "remove", "qwen4-35b", "--yes"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(!dir.exists(), "--yes deletes the folder: {}", text(&output));
}

#[test]
fn a_dry_run_install_writes_nothing() {
    let sandbox = Sandbox::new("install-dry-run");
    let output = sandbox.run(&["model", "install", "qwen4-35b", "--dry-run"]);
    assert!(output.status.success(), "{}", text(&output));
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("Install (dry-run)"),
        "the description is headed: {stdout}"
    );
    assert!(
        stdout.contains("Nothing changed."),
        "the description closes on the next step: {stdout}"
    );
    assert!(
        !sandbox.root.join("qwen4-35b").exists(),
        "the dry run created no folder: {}",
        text(&output)
    );
    assert!(
        sandbox.calls().is_empty(),
        "the dry run ran nothing: {:?}",
        sandbox.calls()
    );
}

#[test]
fn a_dry_run_is_not_blocked_by_the_refusal() {
    let sandbox = Sandbox::new("install-dry-run-no-input");
    let output = sandbox.run(&["model", "install", "qwen4-35b", "--dry-run", "--no-input"]);
    assert!(
        output.status.success(),
        "the refusal does not reach a dry run: {}",
        text(&output)
    );
    assert!(
        stdout_of(&output).contains("Install (dry-run)"),
        "the description still prints: {}",
        text(&output)
    );
}

#[test]
fn yes_and_no_input_agree_with_a_plain_dry_run() {
    let sandbox = Sandbox::new("install-dry-run-agree");
    let plain = sandbox.run(&["model", "install", "qwen4-35b", "--dry-run"]);
    let forced = sandbox.run(&["model", "install", "qwen4-35b", "--dry-run", "--yes"]);
    let refused = sandbox.run(&["model", "install", "qwen4-35b", "--dry-run", "--no-input"]);
    assert!(plain.status.success(), "{}", text(&plain));
    assert_eq!(
        stdout_of(&forced),
        stdout_of(&plain),
        "--yes beside --dry-run means the same: {}",
        text(&forced)
    );
    assert_eq!(
        stdout_of(&refused),
        stdout_of(&plain),
        "--no-input beside --dry-run means the same: {}",
        text(&refused)
    );
}

#[test]
fn a_dry_run_removal_keeps_the_files() {
    let sandbox = Sandbox::new("remove-dry-run");
    let dir = seed_model_folder(&sandbox);
    let output = sandbox.run(&["model", "remove", "qwen4-35b", "--dry-run"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(
        stdout_of(&output).contains("Remove (dry-run)"),
        "the description is headed: {}",
        text(&output)
    );
    assert!(
        dir.join("qwen4-35b-a3b-ht4.hgn").exists(),
        "the dry run deleted nothing: {}",
        text(&output)
    );
    let calls = sandbox.calls();
    assert!(
        calls.iter().all(|call| call.contains("ps")),
        "the dry run only asked what runs: {calls:?}"
    );
}

#[test]
fn the_plan_alias_answers_like_the_dry_run_flag() {
    let sandbox = Sandbox::new("upgrade-plan-alias");
    let alias = sandbox.run(&["upgrade", "--plan"]);
    let flag = sandbox.run(&["upgrade", "--dry-run"]);
    assert!(alias.status.success(), "{}", text(&alias));
    assert!(flag.status.success(), "{}", text(&flag));
    assert_eq!(
        stdout_of(&alias),
        stdout_of(&flag),
        "--plan is --dry-run under the name it carried before"
    );
    assert!(
        stdout_of(&flag).contains("Upgrade (dry-run)"),
        "the description is headed: {}",
        stdout_of(&flag)
    );
    let plan = stdout_of(&flag);
    assert!(
        plan.contains("rewrite HALOGEN_CHECKPOINT in config"),
        "the models scope names the key the switch rewrites: {plan}"
    );
    assert!(
        !plan.contains("HALOGEN_QUANT"),
        "the plan never names a key the config does not carry: {plan}"
    );
    let calls = sandbox.calls();
    assert!(
        calls.iter().all(|call| call.contains("ps")),
        "the dry run only asked what runs: {calls:?}"
    );
}

#[test]
fn an_upgrade_refuses_the_stop_before_it_pulls() {
    let sandbox = Sandbox::new("upgrade-pipe");
    write(sandbox.state_file(), "halogen-flash running -\n").expect("state");
    let output = sandbox.run(&["upgrade", "--engine"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the upgrade exits with the code of its class: {}",
        text(&output)
    );
    let stderr = stderr_of(&output);
    assert!(
        stderr.contains("Stop it to upgrade"),
        "the failure names the question: {stderr}"
    );
    let calls = sandbox.calls();
    assert!(
        !calls.iter().any(|call| call.contains(" pull ")),
        "the refused upgrade pulled nothing: {calls:?}"
    );
    assert!(
        !calls.iter().any(|call| call.contains(" stop ")),
        "the refused upgrade stopped nothing: {calls:?}"
    );
    let state = read_to_string(sandbox.state_file()).unwrap_or_default();
    assert!(
        state.contains("halogen-flash running"),
        "the server is still up: {state}"
    );
}

/// A local address nothing listens on: a fetch pointed at it fails at once,
/// so the test never reaches the real upstream.
fn closed_proxy() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = listener.local_addr().expect("the bound address").port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

#[test]
fn an_upgrade_with_a_stale_cache_never_claims_up_to_date() {
    let sandbox = Sandbox::new("upgrade-stale-cache");
    let path = config_file(&sandbox);
    let content = read_to_string(&path).expect("read back");
    let pinned = content.replace(
        "HALOGEN_IMAGE=ghcr.io/peonist-ai/halogen-flash-server:latest",
        "HALOGEN_IMAGE=ghcr.io/peonist-ai/halogen-flash-server:0.1.0"
    );
    assert!(
        pinned.contains("halogen-flash-server:0.1.0"),
        "the settings carry the numeric pin: {pinned}"
    );
    write(&path, pinned).expect("the config with the pin");
    let cache = sandbox.root.join("cache/xenon/upstream-registry.json");
    let mut registry: serde_json::Value =
        serde_json::from_str(&read_to_string(&cache).expect("the seeded cache"))
            .expect("the seeded cache parses");
    registry["fetched_at"] = serde_json::Value::from(0);
    write(&cache, registry.to_string()).expect("the aged cache");
    let proxy = closed_proxy();
    let output = sandbox.run_with_env(
        &["upgrade", "--engine", "--yes"],
        &[("HTTPS_PROXY", &proxy), ("NO_PROXY", "")]
    );
    assert!(
        lacks(&output, "up to date"),
        "a cache the upstream did not answer for cannot claim the image is current: {}",
        text(&output)
    );
    assert_eq!(
        output.status.code(),
        Some(7),
        "the upgrade fails with the code of its class when the upstream cannot be reached: {}",
        text(&output)
    );
    let calls = sandbox.calls();
    assert!(
        !calls.iter().any(|call| call.contains(" pull ")),
        "the failed refresh pulled nothing: {calls:?}"
    );
}

/// The update report over a fresh seeded cache closes on the date the facts
/// were read: the report carries a value, never a verdict of the check.
#[test]
fn update_over_a_fresh_cache_reports_the_date_it_read() {
    let sandbox = Sandbox::new("update-fresh-cache");
    let proxy = closed_proxy();
    let output = sandbox.run_with_env(&["update"], &[("HTTPS_PROXY", &proxy), ("NO_PROXY", "")]);
    assert!(
        output.status.success(),
        "the update reports over a fresh cache: {}",
        text(&output)
    );
    assert!(
        holds(&output, "Registry facts read on"),
        "the report closes on the date it read: {}",
        text(&output)
    );
    for cell in report_cells(&output) {
        assert!(
            !cell.contains('—'),
            "no report cell carries a dash placeholder: {cell:?}"
        );
    }
    for verdict in [
        "Registry fresh",
        "never checked",
        "not checked",
        "changed upstream",
        "the upstream did not answer",
        "stored catalog",
        "built into this binary"
    ] {
        assert!(
            lacks(&output, verdict),
            "the report carries no check verdict, {verdict:?}: {}",
            text(&output)
        );
    }
    assert!(
        lacks(&output, "The upstream did not answer"),
        "a fresh cache never warns: {}",
        text(&output)
    );
}

/// An update over an unreachable upstream answers from the stale cache: it
/// warns about the failure and prints the table with a value in every cell;
/// no verdict line and no dash appears anywhere.
#[test]
fn an_offline_update_answers_from_the_stale_cache() {
    let sandbox = Sandbox::new("update-offline");
    let cache = sandbox.root.join("cache/xenon/upstream-registry.json");
    let mut registry: serde_json::Value =
        serde_json::from_str(&read_to_string(&cache).expect("the seeded cache"))
            .expect("the seeded cache parses");
    registry["fetched_at"] = serde_json::Value::from(0);
    write(&cache, registry.to_string()).expect("the aged cache");
    let proxy = closed_proxy();
    let output = sandbox.run_with_env(&["update"], &[("HTTPS_PROXY", &proxy), ("NO_PROXY", "")]);
    assert!(
        output.status.success(),
        "the offline update answers from the stale cache: {}",
        text(&output)
    );
    assert!(
        holds(&output, "COMPONENT"),
        "the table prints: {}",
        text(&output)
    );
    assert!(
        holds(&output, "The upstream did not answer"),
        "the unreachable upstream warns: {}",
        text(&output)
    );
    assert!(
        lacks(&output, "Registry facts read on"),
        "a registry that never answered carries no date to print: {}",
        text(&output)
    );
    for cell in report_cells(&output) {
        assert!(
            !cell.contains('—'),
            "no report cell carries a dash placeholder: {cell:?}"
        );
    }
    for verdict in ["Registry fresh", "never checked", "not checked"] {
        assert!(
            lacks(&output, verdict),
            "the report carries no check verdict, {verdict:?}: {}",
            text(&output)
        );
    }
}

/// The update document over a cache that names a newer Halogen Flash: one
/// clean JSON document on stdout, every component row in it, and
/// `updates_available` true — the seeded cache forces the verdict without
/// the network.
#[test]
fn the_update_json_signals_an_available_update() {
    let sandbox = Sandbox::new("update-json");
    let path = config_file(&sandbox);
    let content = read_to_string(&path).expect("read back");
    let pinned = content.replace(
        "HALOGEN_IMAGE=ghcr.io/peonist-ai/halogen-flash-server:latest",
        "HALOGEN_IMAGE=ghcr.io/peonist-ai/halogen-flash-server:0.1.0"
    );
    write(&path, pinned).expect("the config with the pin");
    let cache = sandbox.root.join("cache/xenon/upstream-registry.json");
    let mut registry: serde_json::Value =
        serde_json::from_str(&read_to_string(&cache).expect("the seeded cache"))
            .expect("the seeded cache parses");
    registry["image"]["tags"] = serde_json::json!(["99.0.0"]);
    write(&cache, registry.to_string()).expect("the cache with the newer tag");
    let proxy = closed_proxy();
    let output = sandbox.run_with_env(
        &["update", "--json"],
        &[("HTTPS_PROXY", &proxy), ("NO_PROXY", "")]
    );
    assert!(
        output.status.success(),
        "the update document prints: {}",
        text(&output)
    );
    let document = json_doc(&output);
    assert_eq!(
        document["updates_available"],
        serde_json::json!(true),
        "the newer tag is an update to apply: {document}"
    );
    let components = document["components"]
        .as_array()
        .expect("the components are an array");
    assert!(
        components.len() >= 2,
        "the CLI and Halogen Flash rows print: {document}"
    );
    for component in components {
        for key in ["component", "current", "latest", "status"] {
            assert!(
                component[key].is_string(),
                "the row carries {key} as a string: {component}"
            );
        }
    }
}

/// A sandbox whose models folder holds one complete main model and one
/// interrupted one: the update report lists both, the interrupted one with
/// its finish hint. The main model carries the exact sizes the seeded
/// cache gives its files, so the folder reads complete without the network.
fn sandbox_with_model_rows() -> Sandbox {
    let sandbox = Sandbox::new("update-model-rows");
    let cache: serde_json::Value = serde_json::from_str(
        &read_to_string(sandbox.root.join("cache/xenon/upstream-registry.json"))
            .expect("the seeded cache")
    )
    .expect("the seeded cache parses");
    let main = sandbox.root.join("models");
    create_dir_all(&main).expect("the main model folder");
    for name in [CHECKPOINT_FILE_V2, NGRAM_FILE] {
        let size = cache["models"]["qwen"]["files"]
            .as_array()
            .expect("the qwen files")
            .iter()
            .find(|file| file["path"] == serde_json::json!(name))
            .and_then(|file| file["size"].as_u64())
            .expect("the qwen file size");
        let path = main.join(name);
        std::fs::File::create(&path)
            .expect("the weights file")
            .set_len(size)
            .expect("the weights size");
    }
    for name in TOKENIZER_REQUIRED {
        let path = main.join(name);
        create_dir_all(path.parent().expect("the tokenizer parent"))
            .expect("the tokenizer folder");
        write(&path, b"{}").expect("the tokenizer file");
    }
    let partial = sandbox.root.join("qwen27b");
    create_dir_all(&partial).expect("the qwen27b folder");
    write(partial.join("stray"), b"x").expect("the stray file");
    sandbox
}

/// The update report lists the models that sit on disk: the interrupted one
/// with its `partial` state and the finish hint, the whole one with the state
/// of its files. Every installed model carries its own row, and every cell
/// carries a value.
#[test]
fn the_update_report_lists_the_models_on_disk() {
    let sandbox = sandbox_with_model_rows();
    let proxy = closed_proxy();
    let output = sandbox.run_with_env(&["update"], &[("HTTPS_PROXY", &proxy), ("NO_PROXY", "")]);
    assert!(
        output.status.success(),
        "the update reports over the models on disk: {}",
        text(&output)
    );
    assert!(
        holds(&output, "Qwen3.8-Flash-Next"),
        "the main model prints: {}",
        text(&output)
    );
    assert!(
        holds(&output, "Qwen3.8-27B"),
        "the interrupted model prints: {}",
        text(&output)
    );
    assert!(
        holds(&output, "partial"),
        "the interrupted model carries its verdict: {}",
        text(&output)
    );
    assert!(
        holds(&output, "Qwen3.8-27B is partial"),
        "the finish hint travels under the table: {}",
        text(&output)
    );
    assert!(
        holds(&output, "not published"),
        "the model whose upstream stayed silent states that no date arrived: {}",
        text(&output)
    );
    for cell in report_cells(&output) {
        assert!(
            !cell.contains('—'),
            "no report cell carries a dash placeholder: {cell:?}"
        );
    }
}

/// The update document keeps every model row, as the text table does.
#[test]
fn the_update_json_keeps_every_model_row() {
    let sandbox = sandbox_with_model_rows();
    let proxy = closed_proxy();
    let output = sandbox.run_with_env(
        &["update", "--json"],
        &[("HTTPS_PROXY", &proxy), ("NO_PROXY", "")]
    );
    assert!(
        output.status.success(),
        "the update document prints over the models on disk: {}",
        text(&output)
    );
    let document = json_doc(&output);
    let components = document["components"]
        .as_array()
        .expect("the components are an array");
    assert!(
        document["checked"].is_string(),
        "the document carries the date the facts were read: {document}"
    );
    for component in components {
        for field in ["current", "latest", "status"] {
            let value = component[field].as_str().unwrap_or_default();
            assert!(
                !value.contains('—'),
                "no cell carries a dash, {} is {value:?}: {component}",
                component["component"]
            );
            assert!(!value.is_empty(), "no cell stays empty: {component}");
        }
    }
    let names: Vec<&str> = components
        .iter()
        .filter_map(|component| component["component"].as_str())
        .collect();
    assert!(
        names.contains(&"qwen3.8"),
        "the main model row prints: {names:?}"
    );
    assert!(
        names.contains(&"qwen27b"),
        "the interrupted model row prints: {names:?}"
    );
    let interrupted = components
        .iter()
        .find(|component| component["component"] == "qwen27b")
        .expect("the interrupted model row");
    assert_eq!(
        interrupted["status"],
        serde_json::json!("partial"),
        "the interrupted model states the state of its files: {interrupted}"
    );
    let current = interrupted["current"]
        .as_str()
        .expect("the interrupted model's current cell is a string");
    assert!(
        current.len() == 10 && current.as_bytes()[4] == b'-' && current.as_bytes()[7] == b'-',
        "the interrupted model's current cell carries the date its files hold, not a state word: {interrupted}"
    );
    assert_eq!(
        interrupted["latest"],
        serde_json::json!("not published"),
        "the interrupted model carries the date column: {interrupted}"
    );
    let hints = document["action_hints"]
        .as_array()
        .expect("the interrupted model carries a hint, so the hints travel");
    assert!(
        hints.iter().any(|hint| hint
            .as_str()
            .is_some_and(|hint| hint.starts_with("Qwen3.8-27B is partial"))),
        "the finish hint reaches the document: {hints:?}"
    );
    for name in ["qwen3.8", "qwen27b"] {
        let row = components
            .iter()
            .find(|component| component["component"] == name)
            .expect("the model row");
        assert_eq!(
            row["latest"],
            serde_json::json!("not published"),
            "the closed proxy answers no date, so the row states that the date never arrived: {row}"
        );
    }
    let document_text = document.to_string();
    for verdict in [
        "Registry fresh",
        "never checked",
        "not checked",
        "changed upstream",
        "the upstream did not answer",
        "stored catalog",
        "built into this binary"
    ] {
        assert!(
            !document_text.contains(verdict),
            "the document carries no check verdict, {verdict:?}: {document_text}"
        );
    }
}

/// A sandbox whose models scope rechecks nothing and whose CLI build fails:
/// the Loom package makes the recheck a no-op, and the failing `cargo` makes
/// the CLI build fail without a real build.
fn sandbox_with_failing_cli_build() -> Sandbox {
    let sandbox = Sandbox::new("upgrade-cli-fail");
    let package = sandbox.root.join("models/package");
    create_dir_all(&package).expect("the package folder");
    write(package.join("model.json"), "{}").expect("the package manifest");
    let path = config_file(&sandbox);
    let content = read_to_string(&path).expect("read back");
    write(
        &path,
        format!("{content}\nHALOGEN_CHECKPOINT={}", package.display())
    )
    .expect("the config with the package");
    let cargo = sandbox.root.join("bin/cargo");
    write(&cargo, "#!/bin/sh\nexit 1\n").expect("the failing cargo");
    set_permissions(&cargo, Permissions::from_mode(0o755)).expect("the cargo mode");
    sandbox
}

/// A sandbox whose CLI rebuild succeeds and whose install path already holds
/// a binary: `git init` makes the sandbox its own repository root, so the
/// built-binary path resolves inside it; the `cargo` stub exits 0 without
/// building; and the "build" product and the installed binary are stand-in
/// files. The test runs it with `HOME` set to the sandbox, which puts the
/// install path there too.
fn sandbox_with_installed_cli() -> Sandbox {
    let sandbox = Sandbox::new("upgrade-cli-keep");
    let init = Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(&sandbox.root)
        .output()
        .expect("git runs in the sandbox");
    assert!(
        init.status.success(),
        "the sandbox becomes the repository root: {}",
        text(&init)
    );
    let cargo = sandbox.root.join("bin/cargo");
    write(&cargo, "#!/bin/sh\nexit 0\n").expect("the succeeding cargo");
    set_permissions(&cargo, Permissions::from_mode(0o755)).expect("the cargo mode");
    let built = sandbox.root.join("target/release/xenon");
    create_dir_all(built.parent().expect("the built path has a parent"))
        .expect("the build folder");
    write(&built, b"the new build").expect("the built binary");
    let installed = sandbox.root.join(".local/bin/xenon");
    create_dir_all(installed.parent().expect("the install path has a parent"))
        .expect("the bin folder");
    write(&installed, b"the installed binary").expect("the installed binary");
    sandbox
}

/// A plain upgrade finishes when the CLI build fails: the failing rebuild
/// warns, and the sweep, the stamp, and the budget check still run.
#[test]
fn a_plain_upgrade_finishes_when_the_cli_build_fails() {
    let sandbox = sandbox_with_failing_cli_build();
    let proxy = closed_proxy();
    let output = sandbox.run_with_env(
        &["upgrade", "--yes"],
        &[("HTTPS_PROXY", &proxy), ("NO_PROXY", "")]
    );
    assert!(
        output.status.success(),
        "the plain upgrade exits 0 over a failing CLI build: {}",
        text(&output)
    );
    assert!(
        holds(&output, "The CLI binary did not install"),
        "the failing build warns: {}",
        text(&output)
    );
    assert!(
        holds(&output, "The upgrade is done."),
        "the run finishes: {}",
        text(&output)
    );
    let state = read_to_string(sandbox.root.join("config/xenon/state.env")).unwrap_or_default();
    assert!(
        state.contains("engine.models.npu.cli"),
        "the stamp names every scope: {state}"
    );
}

/// The CLI scope named alone fails the run when the build fails: the user
/// asked for the CLI, and the failure is the answer.
#[test]
fn a_cli_upgrade_alone_fails_when_the_cli_build_fails() {
    let sandbox = sandbox_with_failing_cli_build();
    let proxy = closed_proxy();
    let output = sandbox.run_with_env(
        &["upgrade", "--cli", "--yes"],
        &[("HTTPS_PROXY", &proxy), ("NO_PROXY", "")]
    );
    assert!(
        !output.status.success(),
        "the named CLI scope fails the run: {}",
        text(&output)
    );
    assert!(
        holds(&output, "the release build failed"),
        "the failure names the build: {}",
        text(&output)
    );
    let state = read_to_string(sandbox.root.join("config/xenon/state.env")).unwrap_or_default();
    assert!(
        !state.contains("LAST_UPGRADE"),
        "the failed run stamps nothing: {state}"
    );
}

/// A scoped CLI upgrade keeps the previous binary: the install path carries
/// the new build, the version it replaced stays beside it as `xenon.prev`,
/// and no staging file is left behind.
#[test]
fn a_cli_upgrade_keeps_the_previous_binary() {
    let sandbox = sandbox_with_installed_cli();
    let proxy = closed_proxy();
    let home = sandbox.root.display().to_string();
    let output = sandbox.run_with_env(
        &["upgrade", "--cli", "--yes"],
        &[("HTTPS_PROXY", &proxy), ("NO_PROXY", ""), ("HOME", &home)]
    );
    assert!(
        output.status.success(),
        "the CLI upgrade succeeds: {}",
        text(&output)
    );
    let bin = sandbox.root.join(".local/bin");
    assert_eq!(
        read(bin.join("xenon")).expect("the installed binary"),
        b"the new build",
        "the new binary replaced the installed one"
    );
    assert_eq!(
        read(bin.join("xenon.prev")).expect("the retained copy"),
        b"the installed binary",
        "the replaced version stays as the recovery anchor"
    );
    assert!(
        !bin.join("xenon.tmp").exists() && !bin.join("xenon.prev.tmp").exists(),
        "no staging file is left behind"
    );
}

/// A scoped run that fails after a scope already landed: the summary names
/// the applied scope and the command that continues, the run still exits
/// non-zero, and the stamp stays unwritten.
#[test]
fn a_mid_run_failure_names_the_applied_scopes_and_the_command() {
    let sandbox = sandbox_with_failing_cli_build();
    let proxy = closed_proxy();
    let output = sandbox.run_with_env(
        &["upgrade", "--models", "--cli", "--yes"],
        &[("HTTPS_PROXY", &proxy), ("NO_PROXY", "")]
    );
    assert!(
        !output.status.success(),
        "the mid-run failure fails the run: {}",
        text(&output)
    );
    assert!(
        holds(&output, "The upgrade applied models, then stopped"),
        "the summary names the applied scope: {}",
        text(&output)
    );
    assert!(
        holds(&output, "Run xenon upgrade --models --cli again to finish"),
        "the summary names the command that continues: {}",
        text(&output)
    );
    let state = read_to_string(sandbox.root.join("config/xenon/state.env")).unwrap_or_default();
    assert!(
        !state.contains("LAST_UPGRADE"),
        "the failed run stamps nothing: {state}"
    );
}

#[test]
fn the_bootstrap_refuses_a_pipe() {
    let sandbox = Sandbox::new("init-pipe");
    remove_dir_all(sandbox.root.join("models")).expect("the model folder goes");
    let output = sandbox.run(&["init"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the bootstrap exits with the code of its class: {}",
        text(&output)
    );
    let stderr = stderr_of(&output);
    assert!(
        stderr.contains("Set the machine up now"),
        "the failure names the question: {stderr}"
    );
    assert!(
        stderr.contains("--yes"),
        "the failure names the flag: {stderr}"
    );
    assert!(
        !stdout_of(&output).contains("Set the machine up now"),
        "the question is not on stdout: {}",
        stdout_of(&output)
    );
}

#[test]
fn config_list_json_is_one_clean_document() {
    let sandbox = Sandbox::new("config-list-json");
    let output = sandbox.run(&["config", "list", "--json"]);
    let document = json_doc(&output);
    let items = document["items"]
        .as_array()
        .expect("the items are an array");
    assert!(!items.is_empty(), "the settings carry keys: {document}");
    assert_eq!(
        document["total"],
        items.len(),
        "the whole list, no limit: {document}"
    );
    for item in items {
        assert!(item["key"].is_string(), "the item carries a key: {item}");
        assert!(
            item["value"].is_string(),
            "the item carries a value: {item}"
        );
    }
    let api_key = items
        .iter()
        .find(|item| item["key"] == "HALOGEN_API_KEY")
        .expect("the settings carry the API key");
    assert!(
        api_key["value"]
            .as_str()
            .is_some_and(|value| !value.contains("hl-gn-")),
        "the secret stays masked: {api_key}"
    );
}

#[test]
fn config_list_json_limit_and_fields_cut_the_document() {
    let sandbox = Sandbox::new("config-list-cuts");
    let output = sandbox.run(&[
        "config", "list", "--json", "--limit", "2", "--fields", "key"
    ]);
    let document = json_doc(&output);
    assert_eq!(
        document["items"].as_array().map_or(0, Vec::len),
        2,
        "two items after the limit: {document}"
    );
    assert!(
        document["total"].as_u64().is_some_and(|total| total > 2),
        "the total still counts the whole list: {document}"
    );
    for item in document["items"]
        .as_array()
        .expect("the items are an array")
    {
        assert!(
            item.as_object().is_some_and(|keys| keys.len() == 1),
            "one key per item: {item}"
        );
        assert!(
            item.get("key").is_some(),
            "the key survives the cut: {item}"
        );
    }
}

#[test]
fn version_json_is_one_clean_document() {
    let sandbox = Sandbox::new("version-json");
    let output = sandbox.run(&["version", "--json"]);
    let document = json_doc(&output);
    assert!(
        document["cli"]["version"].is_string(),
        "the CLI version is a string: {document}"
    );
    assert!(
        document["cli"]["up_to_date"].is_boolean(),
        "the CLI state is a boolean: {document}"
    );
    for key in ["running", "pinned", "upstream"] {
        assert!(
            document["engine"].get(key).is_some(),
            "the engine carries {key}: {document}"
        );
    }
}

#[test]
fn system_json_is_one_clean_document() {
    let sandbox = Sandbox::new("system-json");
    let output = sandbox.run(&["system", "--json"]);
    let document = json_doc(&output);
    assert!(
        document["ready"].is_boolean(),
        "the readiness is a boolean: {document}"
    );
    assert!(
        document["requirements"].is_array(),
        "the requirements are an array: {document}"
    );
    assert!(
        document["cpu_model"].is_string(),
        "the machine facts stay flat: {document}"
    );
}

#[test]
fn doctor_json_is_one_clean_document() {
    let sandbox = Sandbox::new("doctor-json");
    let output = sandbox.run(&["doctor", "--json"]);
    let document = json_doc(&output);
    let items = document["items"]
        .as_array()
        .expect("the items are an array");
    assert!(!items.is_empty(), "the checks always run: {document}");
    assert_eq!(
        document["total"],
        items.len(),
        "the whole list, no limit: {document}"
    );
    for item in items {
        assert!(item["name"].is_string(), "the check carries a name: {item}");
        assert!(
            ["ok", "warning", "failed"].contains(&item["level"].as_str().unwrap_or_default()),
            "the level is one of the three: {item}"
        );
        assert!(
            item["detail"].is_string(),
            "the check carries a detail: {item}"
        );
    }
}

#[test]
fn search_status_json_is_one_clean_document() {
    let sandbox = Sandbox::new("search-json");
    let output = sandbox.run(&["search", "status", "--json"]);
    let document = json_doc(&output);
    assert!(
        document["supported"].is_boolean(),
        "the support state is a boolean: {document}"
    );
    assert!(
        ["unsupported", "running", "stopped", "not_set_up"]
            .contains(&document["service"].as_str().unwrap_or_default()),
        "the service names its state: {document}"
    );
    assert!(
        document["configured"].is_boolean(),
        "the configuration state is a boolean: {document}"
    );
}

#[test]
fn model_unused_json_is_one_clean_document() {
    let sandbox = Sandbox::new("model-unused-json");
    let output = sandbox.run(&["model", "unused", "--json"]);
    let document = json_doc(&output);
    let items = document["items"]
        .as_array()
        .expect("the items are an array");
    assert_eq!(
        document["total"],
        items.len(),
        "the whole list, no limit: {document}"
    );
    for item in items {
        assert!(
            item["path"].is_string(),
            "the artifact names its path: {item}"
        );
        assert!(
            item["bytes"].is_u64(),
            "the artifact carries its bytes: {item}"
        );
        assert!(
            item["gib"].is_u64(),
            "the artifact carries its gibibytes: {item}"
        );
        assert!(
            [
                "another_size",
                "unserved_model",
                "converter_source",
                "empty_folder",
                "unnamed"
            ]
            .contains(&item["reason"].as_str().unwrap_or_default()),
            "the reason is one of the five: {item}"
        );
    }
}

#[test]
fn model_status_json_is_one_clean_document() {
    let sandbox = Sandbox::new("model-status-json");
    let output = sandbox.run(&["model", "status", "--json"]);
    let document = json_doc(&output);
    for key in ["running", "last_used", "freshness", "sidecars", "npu_named"] {
        assert!(
            document.get(key).is_some(),
            "the report carries {key}: {document}"
        );
    }
    assert!(
        document["sidecars"].is_array(),
        "the sidecars are an array: {document}"
    );
    assert!(
        document["npu_named"].is_boolean(),
        "the named state is a boolean: {document}"
    );
}

#[test]
fn model_detail_json_is_one_clean_document() {
    let sandbox = Sandbox::new("model-detail-json");
    let output = sandbox.run(&["model", "detail", "qwen4-35b", "--json"]);
    let document = json_doc(&output);
    assert_eq!(
        document["key"], "qwen4-35b",
        "the key names the model: {document}"
    );
    assert_eq!(
        document["status"], "not installed",
        "the empty folder holds no files: {document}"
    );
    assert!(
        document["directory"].is_string(),
        "the directory names where the files live: {document}"
    );
    assert!(
        document["download_size"].is_string(),
        "the absent model carries the download estimate: {document}"
    );
    assert!(
        document["size"].is_null(),
        "the absent model holds no size: {document}"
    );
    assert_eq!(
        document["npu_models"],
        serde_json::Value::Null,
        "only Qwen names NPU models: {document}"
    );
}

/// The settings the validation tests write against: the model folder on disk
/// with a model configuration that names a small native context, the model
/// recorded as the last used one, and a context already written so the pool
/// and the context rules have something to judge.
///
/// `MODELS_DIR` names the main model's folder, the way a real machine writes
/// it, so the folder the validation reads is the one the test seeds.
///
/// The host reserve stays at 1 GiB, so the memory budget passes on machines
/// of every size the tests run on, the smallest included.
fn sandbox_with_small_model() -> Sandbox {
    let sandbox = Sandbox::new("config-validation");
    let root = sandbox.root.join("models").join("halogen");
    let dir = root.join("qwen4-35b");
    create_dir_all(&dir).expect("the model folder");
    write(
        dir.join("config.json"),
        br#"{"max_position_embeddings": 262144}"#
    )
    .expect("the model configuration");
    let config_path = config_file(&sandbox);
    let content = read_to_string(&config_path).expect("read back");
    let content = content
        .replace(
            &format!("MODELS_DIR={}", sandbox.root.join("models").display()),
            &format!("MODELS_DIR={}", dir.display())
        )
        .replace(
            "HALOGEN_KV_SLOTS=4",
            "HALOGEN_KV_SLOTS=4\nHALOGEN_CTX=262144\nHALOGEN_HOST_RESERVE_GIB=1"
        );
    write(&config_path, content).expect("the config with the context");
    write(
        config_path
            .parent()
            .expect("the config dir")
            .join("state.env"),
        b"LAST_MODEL=qwen4-35b\n"
    )
    .expect("the machine state");
    sandbox
}

/// The config file the sandbox writes.
fn config_file(sandbox: &Sandbox) -> PathBuf {
    sandbox.root.join("config/xenon/config.env")
}

/// A sandbox whose settings carry a tuned pool narrower than the context:
/// the seed writes `HALOGEN_KV_POOL_POSITIONS` beside the context, the way
/// a tuned machine leaves it.
fn sandbox_with_narrow_pool() -> Sandbox {
    let sandbox = sandbox_with_small_model();
    let path = config_file(&sandbox);
    let content = read_to_string(&path).expect("read back");
    let content = content.replace(
        "HALOGEN_CTX=262144",
        "HALOGEN_CTX=262144\nHALOGEN_KV_POOL_POSITIONS=131072"
    );
    write(&path, content).expect("the config with the narrow pool");
    sandbox
}

#[test]
fn a_context_past_the_native_without_yarn_is_refused() {
    let sandbox = sandbox_with_small_model();
    let before = read_to_string(config_file(&sandbox)).expect("read back");
    let output = sandbox.run(&["config", "set", "HALOGEN_CTX", "1048576"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the refusal exits with the code of its class: {}",
        text(&output)
    );
    assert!(
        holds(&output, "without `HALOGEN_ROPE_YARN`"),
        "the refusal names the cause: {}",
        text(&output)
    );
    assert!(
        lacks(&output, "HALOGEN_CTX = 1048576"),
        "the refused write reports nothing written: {}",
        text(&output)
    );
    assert_eq!(
        read_to_string(config_file(&sandbox)).expect("read back"),
        before,
        "the file stays untouched"
    );
}

#[test]
fn a_pool_below_the_context_is_refused() {
    let sandbox = sandbox_with_small_model();
    let output = sandbox.run(&["config", "set", "HALOGEN_KV_POOL_POSITIONS", "131072"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the refusal exits with the code of its class: {}",
        text(&output)
    );
    assert!(
        holds(&output, "holds less than one full-length request"),
        "the refusal names the cause: {}",
        text(&output)
    );
    let file = read_to_string(config_file(&sandbox)).expect("read back");
    assert!(
        !file.contains("HALOGEN_KV_POOL_POSITIONS"),
        "the file stays untouched: {file}"
    );
}

#[test]
fn kv8_is_written_with_the_numeric_warning() {
    let sandbox = sandbox_with_small_model();
    let output = sandbox.run(&["config", "set", "HALOGEN_KV8", "1"]);
    assert!(
        output.status.success(),
        "the write lands: {}",
        text(&output)
    );
    assert!(
        holds(&output, "HALOGEN_KV8 = 1"),
        "the write reports the value: {}",
        text(&output)
    );
    assert!(
        holds(&output, "NUMERIC"),
        "the warning names what the 8-bit cache does: {}",
        text(&output)
    );
    let file = read_to_string(config_file(&sandbox)).expect("read back");
    assert!(
        file.contains("HALOGEN_KV8=1"),
        "the file carries the write: {file}"
    );
}

#[test]
fn an_ordinary_key_is_written_without_findings() {
    let sandbox = Sandbox::new("config-ordinary-key");
    let output = sandbox.run(&["config", "set", "HALOGEN_REASONING_EFFORT", "low"]);
    assert!(
        output.status.success(),
        "the write lands: {}",
        text(&output)
    );
    assert!(
        holds(&output, "HALOGEN_REASONING_EFFORT = low"),
        "the write reports the value: {}",
        text(&output)
    );
    let stderr = stderr_of(&output);
    assert!(!stderr.contains("▲"), "no warning line appears: {stderr}");
    assert!(!stderr.contains("✖"), "no error line appears: {stderr}");
}

#[test]
fn an_unknown_key_is_still_refused() {
    let sandbox = Sandbox::new("unknown-key");
    let output = sandbox.run(&["config", "set", "NO_SUCH_KEY", "1"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the unknown key exits with the code of its class: {}",
        text(&output)
    );
    assert!(
        holds(&output, "NO_SUCH_KEY"),
        "the refusal names the key: {}",
        text(&output)
    );
}

#[test]
fn a_context_write_past_the_native_without_yarn_is_refused() {
    let sandbox = sandbox_with_small_model();
    let before = read_to_string(config_file(&sandbox)).expect("read back");
    let output = sandbox.run(&["config", "context", "1048576"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the refusal exits with the code of its class: {}",
        text(&output)
    );
    assert!(
        holds(&output, "without `HALOGEN_ROPE_YARN`"),
        "the refusal names the cause: {}",
        text(&output)
    );
    assert!(
        lacks(&output, "HALOGEN_CTX = 1048576"),
        "the refused write reports nothing written: {}",
        text(&output)
    );
    assert_eq!(
        read_to_string(config_file(&sandbox)).expect("read back"),
        before,
        "the file stays untouched"
    );
}

#[test]
fn a_context_raise_past_the_pool_says_both_numbers() {
    let sandbox = sandbox_with_narrow_pool();
    let before = read_to_string(config_file(&sandbox)).expect("read back");
    let output = sandbox.run(&["config", "context", "524288"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the refusal exits with the code of its class: {}",
        text(&output)
    );
    let body = text(&output);
    assert!(
        holds(&output, "holds less than one full-length request"),
        "the refusal names the cause: {body}"
    );
    assert!(
        body.contains("131072") && body.contains("524288"),
        "the refusal carries both numbers, the pool and the context: {body}"
    );
    assert!(
        body.contains("raise HALOGEN_KV_POOL_POSITIONS")
            || body.contains("Raise HALOGEN_KV_POOL_POSITIONS"),
        "the refusal says what to change: {body}"
    );
    let file = read_to_string(config_file(&sandbox)).expect("read back");
    assert_eq!(file, before, "the file stays untouched: {file}");
}

#[test]
fn the_report_lists_the_context_the_pool_and_the_slots() {
    let sandbox = sandbox_with_small_model();
    let output = sandbox.run(&["config", "context"]);
    assert!(
        output.status.success(),
        "the report runs: {}",
        text(&output)
    );
    let stdout = stdout_of(&output);
    assert!(
        stdout.contains("HALOGEN_CTX") && stdout.contains("262144"),
        "the report names the context: {stdout}"
    );
    assert!(
        stdout.contains("HALOGEN_KV_POOL_POSITIONS")
            && stdout.contains("the server sizes the pool itself"),
        "the unwritten pool reads as the server's own sizing: {stdout}"
    );
    assert!(
        stdout.contains(&format!("HALOGEN_KV_SLOTS{}4", " ".repeat(12))),
        "the report names the conversations at once: {stdout}"
    );
}

#[test]
fn an_unrelated_key_set_stays_silent_about_the_pool() {
    let sandbox = sandbox_with_small_model();
    let output = sandbox.run(&["config", "set", "PORT", "8888"]);
    assert!(
        output.status.success(),
        "the write lands: {}",
        text(&output)
    );
    let stderr = stderr_of(&output);
    assert!(
        !stderr.contains("sizes the pool itself"),
        "an unrelated write stays silent about the pool the server will size: {stderr}"
    );
    let output = sandbox.run(&["config", "set", "HALOGEN_MAX_TOK", "16384"]);
    assert!(
        output.status.success(),
        "the memory write lands: {}",
        text(&output)
    );
    let stderr = stderr_of(&output);
    assert!(
        stderr.contains("sizes the pool itself"),
        "a write that touches a memory key still reports the pool the server sizes: {stderr}"
    );
}
