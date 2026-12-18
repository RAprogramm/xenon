# Troubleshooting

Quick fixes first:

- **Do not use sudo** — `xenon init`, `xenon upgrade`, and `xenon model use` must run as your normal user. Rootless podman owns the container; root would write models to `/root/models`.
- **Container name in use** — a previous run left a stopped Halogen Flash model container (for example `halogen-flash`): `xenon stop` removes stopped leftovers, then start again.
- **Port in use** — change `PORT` in the configuration file or stop whatever holds it.
- **Kernel too old** — the engine needs kernel 7.0+. `xenon init` refuses to continue on an older running kernel; boot a newer one first.
- **WSL2 is not a supported host.** The engine runs on the amdgpu/KFD stack; the GPU registration is refused there. Boot native Linux on the same hardware.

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

The machine-level file at `~/.config/xenon/config.env` is the home of
the configuration. The first run writes it there, with the values the
environment carries and the defaults for the rest. A `config.env` in the
working directory is an override for that checkout: the tool reads it first
and never writes it on its own.

Change the machine-level file for the whole machine, or a file in the working
directory for one checkout. `xenon init` writes into the working-directory file
when there is one and into the machine-level file otherwise.

## The git hooks do not run

The hooks are links to the `xenon` binary in the hooks folder git reads. Check
what is linked and link them again:

```bash
xenon dev hooks status
xenon dev hooks install
```

A hook that is not a link to this binary is left alone on purpose. Remove it
by hand, then run `xenon dev hooks install` again.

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
