---
category: Server
description: Manage NPU sidecar models (status/list/check/fetch/update/probe/serve/autostart)
argument-hint: [status|list|check|fetch|update|probe|host-check|serve|autostart ...]
order: 25
---

A hook normally answers this before it reaches you. If you see it, run `hfs npu $ARGUMENTS` and present its output. Never start or stop the main model from this form unless the subcommand is serve and the user asked for it.
