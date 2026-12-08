---
category: Models
description: Show model table, or start/switch to a selected installed model
argument-hint: [model] [--force]
order: 23
---

A hook normally answers this before it reaches you. If you see it, run `hfs use $ARGUMENTS` with a 600000 ms timeout. With no model argument it shows the running/last-used model and a selection table. With a model argument it switches and reports the "Live: ..." line. Remind the user to pick the matching row in /model after a switch.
