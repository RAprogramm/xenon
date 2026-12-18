---
category: Server
description: The NPU sidecar models: status, list, check, update, probe, serve, stop, autostart
argument-hint: [status|list|check|update|probe|host-check|host-install|serve|autostart ...]
order: 25
---

A hook normally answers this before it reaches you. If you see it, run `xenon model npu $ARGUMENTS` and present its output. Never start or stop the main model from this form unless the subcommand is serve and the user asked for it.
