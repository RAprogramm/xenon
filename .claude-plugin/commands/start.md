---
category: Server
description: Start the server with the last used model
aliases: run
order: 20
---

A hook normally answers this before it reaches you. If you see it, run `xenon start` with a 600000 ms timeout and report its output. This starts the server with the last used model loaded. With no model used yet the server comes up empty; load one with `xenon model use <model>`.