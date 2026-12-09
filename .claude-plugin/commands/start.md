---
category: Server
description: Start the server alone, without a model
aliases: run
order: 20
---

A hook normally answers this before it reaches you. If you see it, run `hfs start` with a 600000 ms timeout and report its output. This starts the server alone: no checkpoint and no NPU models. A model moves in later with `hfs model use <model>`.
