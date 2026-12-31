# Connect coding agents to Xenon

Xenon serves an OpenAI-compatible API at `http://127.0.0.1:8731/v1`, the
default address: `BIND_HOST` and `HALOGEN_PORT` in `~/.config/xenon/config.env`
can name another one, and every address in this guide is then the configured
one. The key comes from `HALOGEN_API_KEY` in the same file. Use the stable
model name `xenon-local` in every client. The server passes unknown model
names to whichever checkpoint is loaded, so `xenon model use <model>` switches
weights without editing client settings.

## Prerequisites

1. Start the server and load a model:

   ```bash
   xenon status
   xenon start
   xenon model list
   xenon model use <model>
   ```

2. Load the key and confirm the endpoint and the served model IDs. `xenon init`
   saves a generated key to `~/.config/xenon/config.env` but does not export
   it to the shell, so export it before the check — routes other than
   `/health` answer 401 without it:

   ```bash
   export HALOGEN_API_KEY="$(sed -n 's/^HALOGEN_API_KEY=//p' ~/.config/xenon/config.env)"
   curl -sS http://127.0.0.1:8731/v1/models \
     -H "Authorization: Bearer ${HALOGEN_API_KEY}"
   ```

The example is Bash; other shells need their own export syntax.
`HALOGEN_API_KEY` must be present in the shell that launches each client. On
this machine, `~/.config/nushell/config.nu` sets it.

## Summary

| Client | Config file | Model ID | Setup command |
| --- | --- | --- | --- |
| Antigravity CLI (`agy`) | `~/.config/nushell/config.nu`, `~/.gemini/antigravity-cli/settings.json` | `xenon-local` | Manual environment block |
| Claude Code | `~/.claude/settings.json` | `xenon-local` | `xenon integrations claude` |
| OpenCode | `~/.config/opencode/opencode.json` | `xenon/xenon-local` | `xenon integrations install`, then `xenon integrations opencode sync` |
| Zerostack | `~/.local/share/zerostack/config.toml` | `xenon-local` | Manual TOML block |

## Antigravity CLI

`agy` 1.5.6 or newer is required; that release added tool declarations in
gateway mode. Use gateway mode with the `openai` wire protocol, which sends
`POST /v1/chat/completions` to the Xenon server.

Add these lines to `~/.config/nushell/config.nu` after `$env.HALOGEN_API_KEY`:

```nu
$env.AGY_LLM_GATEWAY_URL = "http://127.0.0.1:8731"
$env.AGY_LLM_GATEWAY_API_KEY = $env.HALOGEN_API_KEY
$env.AGY_LLM_GATEWAY_WIRE_PROTOCOL = "openai"
$env.AGY_LLM_GATEWAY_MODELS = "xenon-local,qwen3.5-2b"
```

Set the default model in `~/.gemini/antigravity-cli/settings.json` and leave
`modelProvider` unset:

```json
{
  "model": "xenon-local"
}
```

`AGY_LLM_GATEWAY_MODELS` disables catalog discovery and sends the listed IDs
verbatim. `xenon-local` always reaches the active model on the server;
`qwen3.5-2b` selects the small NPU model — confirm `HALOGEN_NPU_MODELS` in
`~/.config/xenon/config.env` names it and the server serves it before adding
or selecting it, because setup can leave the NPU list empty, including on
machines without an NPU. Without this variable, `agy` validates model names
against `/v1/models`, which lists physical checkpoint IDs that disappear on
`xenon model use` and trigger `"model" is no longer available` warnings.

Nushell loads `config.nu` in interactive and login shells. When launching
`agy` from a script, use `nu -l`; `nu -c` alone skips `config.nu`.

Verify the connection:

```bash
nu -l -c 'agy -p "Reply with the single word OK"'
```

Inside `agy`, use `/model` to choose between `xenon-local` and `qwen3.5-2b`.
To resume an existing conversation under gateway mode, pass its ID:

```bash
nu -l -c 'agy --conversation=<conversation-id>'
```

Restart `agy` after changing `AGY_LLM_GATEWAY_*` variables, because the running
process reads them only at startup.

## Claude Code

Run the integration command after setup:

```bash
xenon integrations claude
```

It writes these keys into `~/.claude/settings.json`, backs up the previous
file, and leaves unrelated keys untouched:

- `env.ANTHROPIC_BASE_URL` = `http://127.0.0.1:8731`
- `env.ANTHROPIC_API_KEY` = the server key
- `env.ANTHROPIC_DEFAULT_SONNET_MODEL`, `ANTHROPIC_DEFAULT_OPUS_MODEL`,
  `ANTHROPIC_DEFAULT_HAIKU_MODEL` = `xenon-local`
- `model` = `xenon-local`
- `env.XENON_REPO_DIR` = the checked-out Xenon repository path

Restart Claude Code to apply the settings. On this machine, `~/.claude/settings.json`
already carries these values; `modelPicker.options` also lists physical model
IDs for explicit selection.

## OpenCode

Run the integration installer, then sync the provider:

```bash
xenon integrations install
xenon integrations opencode sync
```

The installer installs the global `/xenon` command. The sync command writes
the `xenon` provider to `~/.config/opencode/opencode.json` (or
`OPENCODE_CONFIG`); it needs a configured Xenon, so run it after `xenon init`.
The provider uses `@opencode/ai/providers/openai-compatible` with `baseURL` =
`http://127.0.0.1:8731/v1`, `Authorization: Bearer {env:HALOGEN_API_KEY}`, and
the single model `xenon-local`. The active model is `xenon/xenon-local`.

`xenon integrations opencode sync` updates only the provider entry, and
`xenon integrations opencode remove <model>` removes a leftover physical-ID
entry from an older configuration. On this machine, `~/.config/opencode/opencode.json`
already has `model: "xenon/xenon-local"` and the `xenon` MCP server.

## Zerostack

Zerostack stores its configuration in
`~/.local/share/zerostack/config.toml`. Define the local provider and key:

```toml
provider = "halogen"
model = "xenon-local"

[custom_providers.halogen]
provider_type = "openai"
base_url = "http://127.0.0.1:8731/v1"
api_style = "completions"

[api_keys]
halogen = "<HALOGEN_API_KEY>"

[advisor]
enabled = true
model = "xenon-local"
```

Verify the resolved configuration with `zerostack --print-config` and run a
single prompt with `zerostack --no-session -p "Reply with the single word OK"`.

On this machine, `[custom_providers.halogen]` and `[api_keys]` are already set,
but `model` and `advisor.model` still name the physical ID
`halogen-qwen4-35b-a3b`. Change both to `xenon-local` so a model switch through
`xenon model use` does not invalidate them.

## Switching models

Run `xenon model list` to see installed models and `xenon model use <key>` to
load one. Clients configured with `xenon-local` need no changes and no restart.
Clients that name a physical model ID must be updated or restarted after the
switch.
