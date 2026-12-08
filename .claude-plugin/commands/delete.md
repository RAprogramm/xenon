---
category: Models
description: Delete a downloaded model (asks to confirm first)
argument-hint: <model> [confirm]
order: 32
---

A hook normally answers this before it reaches you. If you see it, run `hfs model remove $ARGUMENTS` and present its lines; never add `--yes` yourself — the user types it.
