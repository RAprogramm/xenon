---
category: Models
description: Switch to a model: stop the current one and wait for the new one
argument-hint: [model] [--force] [--log] [--lowvram]
order: 23
---

A hook normally answers this before it reaches you. If you see it, run `xenon model use $ARGUMENTS` with a 600000 ms timeout. With no model argument it starts the last used model; when nothing was used yet it shows the selection table. With a model argument it switches and reports the "Live: ..." line. Remind the user to pick the matching row in /model after a switch.
