---
category: Server
description: Start the server without a model
aliases: run
order: 20
---

A hook normally answers this before it reaches you. If you see it, run `xenon start` with a 600000 ms timeout and report its output. This starts the server empty: no model and no NPU models. A model moves in later with `xenon model use <model>`.
