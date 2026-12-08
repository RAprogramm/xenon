---
category: Server
description: Start the last used model and wait until it answers
aliases: run
order: 20
---

A hook normally answers this before it reaches you. If you see it, run `hfs model list` to see choices when no model was selected before, then run `hfs use` with the last used installed model with a 600000 ms timeout and report the "Live: ..." line it prints.
