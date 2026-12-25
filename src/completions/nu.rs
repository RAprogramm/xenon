// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The nushell completion: the generated module with the model arguments
//! completing live.
//!
//! `clap_complete_nushell` prints the candidates it can see when the script is
//! written and leaves the model arguments without a completer at all, so a
//! model added after the install never reaches a TAB and the description never
//! shows. The hooks below ask the binary on every TAB instead, through the
//! same protocol the other shells use, and the binary answers with the models
//! that are on the machine now — each with the tasks it serves and the state
//! it is in.
//!
//! The answer comes from the fish protocol: it is the one that carries a
//! description beside every value, which is what the nushell menu shows next
//! to the value it inserts.

use clap::{Command, CommandFactory};
use clap_complete::{engine::ArgValueCompleter, generate};
use clap_complete_nushell::Nushell;

/// The nushell module the shell sources.
#[must_use]
pub fn script() -> String {
    let mut command = <crate::cli::args::Cli as CommandFactory>::command();
    let hooks = model_hooks(&command);
    let mut generated = Vec::new();
    generate(Nushell, &mut command, "xenon", &mut generated);
    let text = String::from_utf8_lossy(&generated);
    live(&text, &hooks)
}

/// The hook of every positional that completes live: the command and the
/// argument it belongs to.
fn model_hooks(command: &Command) -> Vec<(String, String)> {
    let mut hooks = Vec::new();
    collect(command, &mut vec!["xenon".to_string()], &mut hooks);
    hooks
}

/// Walk the command tree and note the positionals a completer answers for.
fn collect(command: &Command, path: &mut Vec<String>, hooks: &mut Vec<(String, String)>) {
    let name = path.join(" ");
    for arg in command.get_arguments() {
        if arg.is_positional() && arg.get::<ArgValueCompleter>().is_some() {
            hooks.push((name.clone(), arg.get_id().to_string()));
        }
    }
    for sub in command.get_subcommands() {
        path.push(sub.get_name().to_string());
        collect(sub, path, hooks);
        path.pop();
    }
}

/// The generated module with the live hooks written into it.
///
/// The static hook of an argument the binary completes itself makes way for the
/// live one: the static list is the set of keys the code held when the script
/// was written, which is exactly what the catalog replaced.
fn live(script: &str, hooks: &[(String, String)]) -> String {
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    let mut lines = script.lines().peekable();
    let mut dropping = false;
    while let Some(line) = lines.next() {
        if dropping {
            if line.trim() == "}" {
                dropping = false;
                if lines.peek().is_some_and(|next| next.trim().is_empty()) {
                    lines.next();
                }
            }
            continue;
        }
        if static_hook(line)
            .is_some_and(|name| hooks.iter().any(|(path, arg)| hook_name(path, arg) == name))
        {
            dropping = true;
            continue;
        }
        if line.trim().starts_with("export extern") {
            current = extern_name(line);
        }
        let name = line
            .trim_start()
            .split(':')
            .next()
            .unwrap_or("")
            .trim_end_matches('?');
        let found = hooks
            .iter()
            .find(|(path, arg)| current.as_deref() == Some(path.as_str()) && arg == name);
        match found {
            Some((path, arg)) => out.push(hooked(line, &hook_name(path, arg))),
            None => out.push(line.to_string())
        }
    }
    let mut text = out.join("\n");
    text.push_str("\n\n");
    text.push_str(CANDIDATES);
    for (path, arg) in hooks {
        text.push('\n');
        text.push_str(&hook_def(path, arg));
    }
    text
}

/// The name the nushell completion of one argument answers under.
fn hook_name(path: &str, arg: &str) -> String {
    format!("nu-complete {path} {arg}")
}

/// The body of the hook of one argument.
///
/// The hooks stand outside the generated module on purpose: a hook defined
/// inside a module never receives `$place`, so it would answer with nothing.
fn hook_def(path: &str, arg: &str) -> String {
    format!(
        "def \"{}\" [place: record] {{\n  xenon-model-candidates $place\n}}\n",
        hook_name(path, arg)
    )
}

/// The name of a static hook the generated module defines, when the line opens
/// one.
fn static_hook(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix("def \"")?;
    let (name, _) = rest.split_once('"')?;
    Some(name.to_string())
}

/// The command the `export extern` line declares.
fn extern_name(line: &str) -> Option<String> {
    let rest = line.trim().trim_start_matches("export extern").trim_start();
    let name = rest.strip_suffix('[')?.trim_end().trim_matches('"');
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// The argument line with the live hook attached to its type.
fn hooked(line: &str, hook: &str) -> String {
    let body = line.trim_end();
    let indent = &body[..body.len() - body.trim_start().len()];
    let rest = body.trim_start();
    let Some((name, after)) = rest.split_once(':') else {
        return line.to_string();
    };
    let after = after.trim_start();
    let (head, comment) = match after.split_once('#') {
        Some((head, comment)) => (head.trim_end(), format!("  #{comment}")),
        None => (after.trim_end(), String::new())
    };
    let head = head
        .split_once(['@', ' '])
        .map_or(head, |(head, _)| head.trim_end());
    format!("{indent}{name}: {head}@\"{hook}\"{comment}")
}

/// The candidates every hook answers with.
const CANDIDATES: &str = r#"# The models the binary knows now: the name the menu shows and inserts, and
# the tasks the model serves and the state it is in beside it.
def xenon-model-candidates [place: record] {
  let typed = ($place.command | default [])
  if ($typed | is-empty) {
    return []
  }
  let words = ($typed | first | split row " " | append ($typed | skip 1))
  let answer = (
    try {
      with-env {COMPLETE: fish} { ^xenon -- ...$words } | complete
    } catch {
      {stdout: ""}
    }
  )
  $answer.stdout | default "" | lines
  | each {|row|
      let parts = ($row | split row "\t")
      let value = ($parts | first)
      let notes = ($parts | skip 1 | str join " · " | split row " · ")
      let notes = if ($notes | first) == $value { $notes | skip 1 } else { $notes }
      {value: $value, description: ($notes | str join " · ")}
    }
  | where {|row| ($row.value | is-not-empty) and not ($row.value | str starts-with "-")}
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_arguments_complete_live() {
        let script = script();
        for command in [
            "xenon model install",
            "xenon model remove",
            "xenon model use"
        ] {
            assert!(
                script.contains(&format!(r#"string@"nu-complete {command} model""#)),
                "{command} carries the live hook"
            );
        }
    }

    #[test]
    fn the_static_model_hook_makes_way_for_the_live_one() {
        let script = script();
        assert!(
            !script.contains("[ \"qwen3.8\""),
            "the keys the code held are not baked into the script"
        );
        assert!(script.contains(r#"string@"nu-complete xenon model detail model""#));
    }

    #[test]
    fn an_argument_the_binary_does_not_complete_keeps_no_hook() {
        let script = script();
        assert!(!script.contains("nu-complete xenon model npu stop"));
        assert!(!script.contains("nu-complete xenon model add"));
    }

    #[test]
    fn the_hook_asks_the_binary_for_the_candidates() {
        let script = script();
        assert!(script.contains("with-env {COMPLETE: fish}"));
        assert!(script.contains("def xenon-model-candidates [place: record]"));
        assert_eq!(
            script.matches("xenon-model-candidates $place").count(),
            4,
            "one hook per model argument"
        );
    }

    #[test]
    fn the_module_keeps_its_shape() {
        let script = script();
        assert!(script.starts_with("module completions {"));
        assert!(script.contains("export use completions *"));
        assert!(script.ends_with("  xenon-model-candidates $place\n}\n"));
        assert_eq!(
            script.matches('{').count(),
            script.matches('}').count(),
            "the blocks the surgery leaves behind still close"
        );
        for command in ["install", "remove", "use", "detail"] {
            assert!(
                script.contains(&format!(
                    "def \"nu-complete xenon model {command} model\" [place: record]"
                )),
                "{command} carries the hook the module defines"
            );
        }
    }
}
