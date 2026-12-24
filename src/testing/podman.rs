// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The podman stand-in.
//!
//! Containers live in the file named by `FAKE_PODMAN_STATE`, one
//! `name state rm` line each: the state is `running` or `exited`, and `rm` is
//! `rm` when the container was started with `--rm`. Every call is appended to
//! the file named by `FAKE_PODMAN_LOG`, so the tests can assert the order
//! things happened in. Like real podman, removing a container that another
//! one borrows the network from is refused — exited or not, the way a
//! power-off leaves the pair behind.

use std::{
    collections::HashMap,
    env,
    fs::{OpenOptions, read_to_string, write},
    io::{BufWriter, Write, stdout},
    path::PathBuf,
    process::ExitCode,
    thread::sleep
};

/// The container state file.
fn state_path() -> PathBuf {
    PathBuf::from(env::var("FAKE_PODMAN_STATE").unwrap_or_default())
}

/// The call log file.
fn log_path() -> PathBuf {
    PathBuf::from(env::var("FAKE_PODMAN_LOG").unwrap_or_default())
}

/// Read the container state.
fn read_state() -> HashMap<String, Container> {
    let mut containers = HashMap::new();
    let Ok(content) = read_to_string(state_path()) else {
        return containers;
    };
    for line in content.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            let name = parts[0].to_string();
            let state = parts[1].to_string();
            let removable = parts.get(2).is_some_and(|flag| *flag == "rm");
            let alone = parts.get(3).is_some_and(|flag| *flag == "alone");
            containers.insert(
                name,
                Container {
                    state,
                    removable,
                    alone
                }
            );
        }
    }
    containers
}

/// Write the container state.
fn write_state(containers: &HashMap<String, Container>) {
    let mut content = String::new();
    for (name, container) in containers {
        let flag = if container.removable { "rm" } else { "-" };
        let alone = if container.alone { " alone" } else { "" };
        let line = format!("{name} {} {flag}{alone}\n", container.state);
        content.push_str(&line);
    }
    let _ = write(state_path(), content);
}

/// What the state file knows about one container.
#[derive(Debug, Clone)]
struct Container {
    /// `running` or `exited`.
    state:     String,
    /// Whether the container was started with `--rm`.
    removable: bool,
    /// Whether the container runs without a checkpoint.
    alone:     bool
}

/// Record the call.
fn log_call(arguments: &[String]) {
    let mut line = "podman".to_string();
    for argument in arguments {
        line.push(' ');
        line.push_str(argument);
    }
    line.push('\n');
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = file.write_all(line.as_bytes());
    }
}

/// The value that follows a flag.
fn value_after(arguments: &[String], flag: &str) -> Option<String> {
    arguments
        .iter()
        .position(|argument| argument == flag)
        .and_then(|index| arguments.get(index + 1))
        .cloned()
}

/// The search service shares the model's network namespace, so it is the one
/// dependent every remove must clear first — exited or not, the way real
/// podman refuses after a power-off.
fn blocked_by_dependents(name: &str, containers: &HashMap<String, Container>) -> bool {
    name != "halogen-search" && containers.contains_key("halogen-search")
}

/// The deterministic id the stand-in hands out for a container name.
fn fake_id(name: &str) -> String {
    format!("fake-{name}")
}

/// The container name behind an id the stand-in handed out.
///
/// A call that asks by name keeps its name; a call that asks by id resolves
/// through the same rule the ids are built with.
fn name_of(argument: &str) -> &str {
    argument.strip_prefix("fake-").unwrap_or(argument)
}

/// Print the names or the ids of the containers that match the filter.
///
/// A quiet call answers with the ids, a format that asks for `.State` gets
/// the state behind the name — the way the real podman fills the template —
/// and every other format prints the name alone.
fn command_ps(rest: &[String], containers: &HashMap<String, Container>) {
    let all = rest.iter().any(|argument| argument == "-a");
    let quiet = rest.iter().any(|argument| argument == "-q");
    let with_state = !quiet && rest.iter().any(|argument| argument.contains(".State"));
    let filter = value_after(rest, "--filter");
    let wanted = filter.map(|value| {
        value
            .trim_start_matches("name=")
            .chars()
            .filter(|character| character.is_ascii_lowercase() || *character == '-')
            .collect::<String>()
    });
    let mut out = BufWriter::new(stdout().lock());
    for (name, container) in containers {
        if !all && container.state != "running" {
            continue;
        }
        if let Some(wanted) = &wanted
            && name != wanted
        {
            continue;
        }
        if quiet {
            let _ = writeln!(out, "{}", fake_id(name));
        } else if with_state {
            let _ = writeln!(out, "{name}|{}", container.state);
        } else {
            let _ = writeln!(out, "{name}");
        }
    }
    let _ = out.flush();
}

/// Answer an inspect with what its template asks for.
///
/// The network template gets the name, the id, and the network mode of every
/// container that exists, the id template gets the ids alone, and the env
/// template gets the image version and the standalone markers.
fn command_inspect(rest: &[String], containers: &HashMap<String, Container>) {
    let template = value_after(rest, "--format").unwrap_or_default();
    let requested: Vec<&str> = requested_names(rest)
        .iter()
        .map(|argument| name_of(argument))
        .collect();
    let mut out = BufWriter::new(stdout().lock());
    if template.contains("NetworkMode") {
        for name in requested {
            if !containers.contains_key(name) {
                continue;
            }
            let mode = if name == "halogen-search" && containers.contains_key("halogen-flash") {
                format!("container:{}", fake_id("halogen-flash"))
            } else {
                "pasta".to_string()
            };
            let _ = writeln!(out, "{name}|{}|{mode}", fake_id(name));
        }
    } else if template.contains(".Id") {
        for name in requested {
            if containers.contains_key(name) {
                let _ = writeln!(out, "{}", fake_id(name));
            }
        }
    } else {
        let _ = out.write_all(b"HALOGEN_IMAGE_VERSION=0.21.0\n");
        for name in requested {
            if containers
                .get(name)
                .is_some_and(|container| container.alone)
            {
                let _ = out.write_all(b"_hg_npu_alone=1\n");
            }
        }
    }
    let _ = out.flush();
}

/// The arguments that name containers, without the format pair.
///
/// The template follows `--format`, so both go out; what stays is what the
/// caller asked about.
fn requested_names(rest: &[String]) -> Vec<&str> {
    let mut names = Vec::new();
    let mut skip_next = false;
    for argument in rest {
        if skip_next {
            skip_next = false;
            continue;
        }
        if argument == "--format" {
            skip_next = true;
            continue;
        }
        names.push(argument.as_str());
    }
    names
}

/// Stop or remove one container.
///
/// A stop always goes through; a remove is refused while another container
/// borrows the network of the target, the way real podman behaves.
fn command_stop_or_rm(
    command: &str,
    rest: &[String],
    containers: &mut HashMap<String, Container>
) -> ExitCode {
    let Some(name) = rest.last() else {
        return ExitCode::SUCCESS;
    };
    if command == "rm" && blocked_by_dependents(name, containers) {
        eprintln!(
            "Error: container {name} has dependent containers which must be removed before it"
        );
        return ExitCode::from(125);
    }
    let removable = containers
        .get(name)
        .is_some_and(|container| container.removable);
    if command == "rm" || removable {
        containers.remove(name);
    } else if let Some(entry) = containers.get_mut(name) {
        entry.state = "exited".to_string();
    }
    write_state(containers);
    println!("{name}");
    ExitCode::SUCCESS
}

/// Start one container and record it in the state.
fn command_run(rest: &[String], containers: &mut HashMap<String, Container>) {
    if env::var("FAKE_PODMAN_NO_RUN").as_deref() == Ok("1") {
        return;
    }
    if let Ok(hold) = env::var("FAKE_PODMAN_HOLD")
        && !hold.is_empty()
    {
        let seconds = hold.parse().unwrap_or_default();
        sleep(std::time::Duration::from_secs(seconds));
    }
    let name = value_after(rest, "--name");
    let removable = rest.iter().any(|argument| argument == "--rm");
    if let Some(name) = name {
        containers.insert(
            name,
            Container {
                state: "running".to_string(),
                removable,
                alone: false
            }
        );
        write_state(containers);
    }
    let _ = stdout().lock().write_all(b"fakecontainerid\n");
}

/// Run a program in a new namespace.
fn command_unshare(rest: &[String]) -> ExitCode {
    let Some(program) = rest.first() else {
        return ExitCode::FAILURE;
    };
    let status = std::process::Command::new(program)
        .args(&rest[1..])
        .status();
    let Ok(status) = status else {
        return ExitCode::FAILURE;
    };
    let code = status.code().unwrap_or(1);
    let code = u8::try_from(code).unwrap_or(1);
    ExitCode::from(code)
}

/// Run the stand-in and report the exit code.
fn execute(arguments: &[String]) -> ExitCode {
    log_call(arguments);
    let Some(command) = arguments.first() else {
        return ExitCode::SUCCESS;
    };
    let rest = &arguments[1..];
    let mut containers = read_state();
    match command.as_str() {
        "--version" | "version" => {
            let _ = stdout().lock().write_all(b"podman version 5.4.0\n");
        }
        "ps" => command_ps(rest, &containers),
        "inspect" => command_inspect(rest, &containers),
        "stop" | "rm" => return command_stop_or_rm(command, rest, &mut containers),
        "run" => command_run(rest, &mut containers),
        "secret" => {
            if rest.first().map(String::as_str) == Some("rm") {
                return ExitCode::SUCCESS;
            }
        }
        "logs" => println!("fake engine line for {arguments:?}"),
        "image" => {
            if rest.first().map(String::as_str) == Some("inspect") {
                let _ = stdout().lock().write_all(b"0.21.0\n");
            }
        }
        "unshare" => return command_unshare(rest),
        _ => {}
    }
    ExitCode::SUCCESS
}

/// Run the stand-in as the program it stands in for.
pub fn run() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    execute(&arguments)
}
