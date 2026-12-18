---
description: Control the local Halogen Flash server; with no arguments, shows what runs now
argument-hint: [status|start|stop|serve|restart|reload|use|install|models|installed|delete|init|help]
---

Act on "$ARGUMENTS":

- empty: run `xenon status`. Present its output as the server status: whether Halogen Flash is running, which model it serves, context, version, port. If it reports the server is not running, say so and give the start commands. Never switch or start anything from this form.
- `start`: run `xenon start` with a 600000 ms timeout. It starts the server with the last used model loaded — detached, waits until it answers. With no model used yet the server comes up empty; load one with `xenon model use <model>`. Report that line.
- `stop`: run `xenon stop` with a 120000 ms timeout. Report its output, then tell the user to bring the server back with `/xenon use`.
- `serve`: run `xenon model npu serve` with a 600000 ms timeout. It starts the server with only the NPU's small models — no big checkpoint — on the same port, and prints "Served: ...". A full model already running keeps the port and the command says so instead of stopping it; only `xenon model use` takes it back. Report the line.
- `restart` or `reload`: run `xenon model restart` with a 600000 ms timeout. It stops the running (or last used) model, starts it again detached, and waits until it answers. Report the line it prints and remind the user that `xenon status` shows when the model is back.
- `use` with no model: run `xenon model use` with a 600000 ms timeout. It starts the last used model, or shows the model table when nothing was used yet.
- `use qwen` or `use qwen4-35b`: run `xenon model use <model>` with a 600000 ms timeout. The command checks the model is installed, stops the running one, starts the named one detached, and prints "Live: ..." once it answers. Report that line and remind the user to pick the matching row in /model so the session label matches the live model.
- `install <model>`: run `xenon model install <model>` and present its lines; it downloads the weights and pulls the image, it does not start the model.
- `models`: run `xenon model list` and list the model ids it prints.
- `installed`: run `xenon model list --filter installed` and present its lines.
- `delete <model>`: run `xenon model remove <model>` and present its lines; never add `--yes` yourself — the user types it.
- `init`: run `xenon init` and present its lines.
- `init` or `setup`: run `xenon init` for the first-time setup; it checks the machine and bootstraps the configuration, the image, and the weights.
- `update`: run `xenon update` to check the engine, the models, and the NPU sidecars for updates; it changes nothing.
- `upgrade` or `refresh`: run `xenon upgrade` to apply what `xenon update` found.
- `log`: run `xenon log` to follow the latest server log live; press Ctrl-C to stop following — the server keeps running.
- `help` or anything unknown: list the commands above with one line each.
