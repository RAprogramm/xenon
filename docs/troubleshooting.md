# Troubleshooting

Quick fixes first:

- **Do not use sudo** — `xenon init`, `xenon upgrade`, and `xenon model use` must run as your normal user. Rootless podman owns the container; root would write models to `/root/models`.
- **Container name in use** — a power-off with the server up leaves the model container and its search sidecar stopped. `xenon start` removes the pair on its own; `xenon stop` does the same by hand, then start again.
- **Port in use** — change `PORT` in the configuration file or stop whatever holds it.
- **Kernel too old** — the engine needs kernel 7.0+. `xenon init` refuses to continue on an older running kernel; boot a newer one first.
- **WSL2 is not a supported host.** The engine runs on the amdgpu/KFD stack; the GPU registration is refused there. Boot native Linux on the same hardware.

## Watch what the CLI does

Every command writes a structured journal to `~/.local/state/xenon/logs/xenon.jsonl.*` — one JSON object per line: the command, its spans with durations, and every failure with its stable `code`. Read the newest lines with `tail -n 20 ~/.local/state/xenon/logs/xenon.jsonl.* | jq .`. For a live, readable view of one run, prefix it: `XENON_LOG=debug xenon start`. An agent reads the same journal through the `events` MCP tool; the `about` tool names the versions and the log locations. A panic writes its own line into the journal before the process dies.

## The upgraded CLI misbehaves

`xenon upgrade --cli` keeps the binary it replaces as `~/.local/bin/xenon.prev`. If the new build misbehaves, restore it: `cp ~/.local/bin/xenon.prev ~/.local/bin/xenon`.

## Status reports the server stopped while it answers

Podman's state can drift from the processes it still runs, for example after
`podman system refresh`. `podman ps` then omits `halogen-flash` while `/health`
still answers. Xenon reads the live engine first: `xenon status` reports
`running (podman state out of sync)` with the `container_state_drift` warning,
and the Mandara widget keeps showing `RUNNING=1` with the served model.

To clear the drift, remove the container Podman lost track of and start a
fresh one:

```bash
xenon stop
xenon model use <model>
```

`xenon stop` removes the drifted container record — `podman ps -a` still lists
it while `podman ps` omits it — and the server restarts under a fresh
container. `xenon model use <model>` alone does not recreate it: the switch
skips the stop because Podman reports the container as not running, and
startup rejects the container that already exists.

## The server will not start

Run `xenon system`. It reads the machine at the moment of the call and lists
every requirement the machine does not meet, each with the way to fix it.

The usual ones:

- **No accelerator** — the machine has no XDNA device. `amd_iommu=off` in the
  kernel command line hides it from its driver. `xenon model npu host-install` removes
  it from every boot config the machine keeps — including the CachyOS options
  config that a kernel update appends to the boot entries — then reboot.
- **No unified memory** — the card maps less than 96 GiB. Add
  `amdgpu.gttsize=122880` and `ttm.pages_limit=31457280` to the kernel
  command line and reboot.
- **No device access** — `/dev/kfd` or the render node is missing. Add your
  user to the `render` and `video` groups, then log out and back in.
- **Kernel too old** — the engine needs kernel 7.0+.

## The configuration file is not where you expect it

`xenon config path` prints the file every command reads, as an absolute path.
It comes from three places, in this order: the file `XENON_CONFIG` names, a
`config.env` in the working directory, and the machine-level file at
`~/.config/xenon/config.env`. The machine-level file is the home of the
configuration: the first run writes it there, with the values the environment
carries and the defaults for the rest. A `config.env` in the working directory
is an override for that checkout, which is why the same command can answer
from two different files in two different folders.

Change the machine-level file for the whole machine, or a file in the working
directory for one checkout. `xenon init` writes into the file it read, so a
checkout that carries its own keeps carrying it. Name a file outright with
`XENON_CONFIG=/path/to/config.env xenon config list` to work on another file
without moving anything.

## The git hooks do not run

Git reads the hooks from `.githooks` only when the clone points at it, and the
hook must carry the executable bit. Point git at the folder and set the bit:

```bash
git config core.hooksPath .githooks
chmod +x .githooks/pre-push
```

The push then runs the same checks CI runs; a failed check stops the push. Fix
the failure and run `git push` again.

## sudo is missing

A minimal Arch install ships without `sudo`, and the setup needs it to install
packages. It stops rather than configure privilege for you. As root:

```bash
pacman -S --needed sudo
usermod -aG wheel youruser
visudo -f /etc/sudoers.d/wheel
```

Add this one line to the file that opens:

```
%wheel ALL=(ALL:ALL) ALL
```

Log out, log back in as `youruser`, then run `xenon init`. Group membership is
fixed when the session starts, so it does not apply to the terminal you ran
`usermod` in.

## GPU not reachable in the container

- Check the host: `ls /dev/kfd /dev/dri` (created by the amdgpu driver).
- Check access, not just groups: your user must be able to open `/dev/kfd`
  read-write and `/dev/dri/render*`. `xenon init` checks this and offers the fix;
  by hand it is `sudo usermod -aG render,video $USER`, then **reboot** (or log
  out and back in) — group membership is fixed when the session starts, so it
  does not apply to the current terminal (`newgrp` only patches one shell).
  On Fedora and Arch the nodes are world-readable/writable by default, so this
  is usually only an issue on Ubuntu; podman's `--group-add keep-groups`
  forwards your groups into the container.
- If startup dies early with a GPU runtime error, the usual cause is a
  missing `--ipc=host`; `xenon model use` always sets it, so this points at a driver
  or permissions problem on the host.

## A Loom program package

- **The start refuses the package: "names no model id"** — the manifest
  carries no usable `model.id` and no override answers. Set the name the
  server answers as: `xenon config set HALOGEN_MODEL_ID <name>`. A blank
  value counts as no override.
- **The start refuses an embedding package** — Halogen Flash does not
  serve embedding packages. Name a text, speech, recognition, image, or
  mesh package instead: `xenon config set HALOGEN_CHECKPOINT <path>`.
- **Every chat request is refused with a 400** — one row serves: a
  `HALOGEN_KV_SLOTS=1` setting, or a one-row package preset in `native`
  mode. `xenon doctor` warns before the start; raise the setting
  (`xenon config set HALOGEN_KV_SLOTS 2`) or keep halogen's own path with
  `HALOGEN_LOOM_MODE=token`.
- **A request field is refused with a 400 that names it** — on a text
  package the server refuses fields it would drop silently: `tools` when
  the chat format has no tool calls, `reasoning: none` when the package
  always thinks, the penalties and `logit_bias` with
  `HALOGEN_LOOM_SAMPLER=0`, `min_p` when the package declares none and the
  overlay is off, and `logprobs` always. `xenon status` and `xenon doctor`
  name them before a request runs, and through the MCP tools the server's
  own words travel into the error.
- **The weight surfaces say there are no model files** — the package is
  served as-is: the download, the fresh recheck, the quant switch, and the
  doctor's weight check name it and hold their hands off. That is the
  truth of a package, not a failure.

## Vision

- **Images are refused with a 400 naming the flag** — `HALOGEN_VISION_TOWER`
  is not set. Re-run `xenon init` and enable vision, or add
  `HALOGEN_VISION_TOWER=1` to config.env by hand.
- **The container exits at startup** — vision is on but
  `qwen38-flash-next-vision.hgn` is missing beside the checkpoint; the engine
  never downloads it. Fixes, in order:
  - `xenon upgrade --models` — offers to download it (0.84 GiB, sha256-verified against
    the repo's live hash).
  - Re-run `xenon init` — it offers the same fetch.
  - By hand: `hf download peonist-ai/halogen-qwen3.8-flash-next qwen38-flash-next-vision.hgn --local-dir ~/models/halogen-models`
- **An `http(s)` image URL is refused by design** — send `data:` URLs or
  bare base64.
- **Check what the running build accepts**: `GET /health` reports whether
  images are accepted and why not.

## Voice

- **The assistant answers in another language or "ignores" the wake word** —
  the transcription model guesses the language of short audio, and a bare wake
  word may come back as `Csinon` or another tongue. `ASR_LANGUAGE` (ru) pins
  the language; the wake matcher accepts close forms, so «зенон» and
  «ксинон» both work.
- **"The recording carried no recognizable speech"** — the turn had no speech
  above the floor. The failed recording is kept for diagnosis, the path is in
  the log (`/tmp/xenon-voice-<pid>/failed-<pid>.wav`); transcribe it by hand to
  compare.
- **A voice switch is lost after a restart** — the switch is written to
  config.env (`VOICE=…`) with the ordinary config rewrite; check
  `grep ^VOICE ~/.config/xenon/config.env`.
- **The reply takes long** — the daemon log prints the stage timings
  (`Recorded X s, transcribed in Y s`, `Reply in Z s`); tool turns add model
  rounds. A request with «подумай» reasons first by design: a filler is
  spoken while it thinks.
- **Barge-in cuts itself off or never fires** — tune `BARGE_DELAY_MS`
  (180 ms by default): raise it when the speaker's own voice trips the
  canceller, lower it when a real interruption is missed.
