---
category: Server
description: Serve the NPU models only — image generation, embeddings, speech — without the big model
order: 24
---

A hook normally answers this before it reaches you. If you see it, run `xenon model npu serve` with a 600000 ms timeout and report the "Served: ..." line: it starts the server with the small models named in config.env and no big model, on the same port, so search and voice work while the coding model sleeps. A full model already running holds that port, and the command says so instead of stopping it — only `xenon model use` takes the port back.
