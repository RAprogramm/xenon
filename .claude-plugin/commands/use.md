---
category: Models
description: Show model table, or start/switch to a selected installed model
argument-hint: [model] [--force] [--log] [--lowvram]
order: 23
---

A hook normally answers this before it reaches you. If you see it, run `hfs model use $ARGUMENTS` with a 600000 ms timeout. With no model argument it shows the running/last-used model and a selection table, or just the table when nothing was used yet. With a model argument it switches and reports the "Live: ..." line. Remind the user to pick the matching row in /model after a switch.
