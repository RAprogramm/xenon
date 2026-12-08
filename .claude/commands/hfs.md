---
description: Control the local Halogen Flash server; with no arguments, shows what runs now
argument-hint: [status|start|run|stop|serve|restart|reload|use|models|installed|delete|init|help]
---

Act on "$ARGUMENTS":

- empty: run `hfs status`. Present its output as the server status: whether Halogen Flash is running, which model it serves, context, version, port. If it reports the server is not running, say so and give the start commands. Never switch or start anything from this form.
- `start` or `run`: run `hfs use` with the first model key from the registry (qwen today) with a 600000 ms timeout. It starts the configured model detached, waits until it answers, and prints "Live: ...". Report that line.
- `stop`: run `hfs stop` with a 120000 ms timeout. Report its output, then tell the user to bring the server back with `/hfs use`.
- `serve`: run `hfs npu serve` with a 600000 ms timeout. It starts the server with only the NPU's small models — no big checkpoint — on the same port, and prints "Served: ...". A full model already running keeps the port and the command says so instead of stopping it; only `start` or `hfs use` takes it back. Report the line.
- `restart` or `reload`: run the restart detached so your own answer survives the model going down: `setsid nohup hfs use <model> --force </dev/null >/dev/null 2>&1 &` (the running one, see `hfs status`). It restarts everything in the right order; the model answers again in a few minutes and `hfs status` shows when it is back.
- `use qwen` or `use inkling`: run `hfs use <model>` with a 600000 ms timeout. The command checks the model is installed, stops the running one, starts the named one detached, and prints "Live: ..." once it answers. Report that line and remind the user to pick the matching row in /model so the session label matches the live model.
- `models`: run `hfs model list` and list the model ids it prints.
- `installed`: run `hfs model list --filter installed` and present its lines.
- `delete qwen` or `delete inkling`: run `hfs model delete $ARGUMENTS` (alias `hfs model remove`) and present its lines; never add `confirm` yourself — the user types it.
- `init`: run `hfs init` and present its lines.
- `setup`: run `hfs setup` for interactive first-time setup.
- `refresh`: run `hfs refresh` after git pull to update images/weights.
- `log`: run `hfs log` to show the latest log output.
- `help` or anything unknown: list the commands above with one line each.
