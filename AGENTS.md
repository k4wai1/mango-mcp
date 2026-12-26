# AGENTS.md — mango-mcp

Guidance for AI agents and contributors working on this repository.

## What this repository ships

- `agent/` — real C sources for the compositor agent module (`src/agent.c`,
  `include/mango/agent/agent.h`).
- `patches/mango-hooks.patch` — minimal upstream hooks for MangoWC `0.19.22`.
- `scripts/apply-patch.sh` — copy `agent/` into a MangoWC checkout and apply the
  hooks (idempotent).
- `scripts/build-combined-patch.sh` — generate the single-file
  `mango-agent-control.patch` attached to releases.
- `mcp-mango/` — Go MCP server (stdio JSON-RPC; NDJSON over the agent socket).
- `README.md` / `README.es.md` — user documentation.

## Conventions

- Edit the C agent in `agent/`, never in a generated patch. Keep the upstream
  hooks in `patches/mango-hooks.patch` small and rebase-friendly. Do not commit
  vendored `src/` checkouts.
- MangoWC's meson globs `src/**/*.c`, so adding `src/agent/agent.c` needs no
  `meson.build` change.
- `mango-agent-control.patch` is generated for releases by
  `scripts/build-combined-patch.sh`; it is not tracked.
- The agent socket is `$XDG_RUNTIME_DIR/mango-agent.sock` (mode `0600`). It is a
  thin dispatcher: AT-SPI2 traversal, image encoding and clipboard work stay in
  the Go server.
- `agent_locked` is a human-only lock. Never add an unlock method to the agent
  socket or make the flag writable by the agent.
- AT-SPI2 needs `org.gnome.desktop.interface toolkit-accessibility=true`;
  Chromium/Brave also need `--force-renderer-accessibility`.
- Under Wayland, AT-SPI `SCREEN` extents are `0,0`; use `WINDOW` coordinates and
  pass `window_id` to the input tools.

## Upstream hooks (keep minimal)

The hooks patch touches eleven upstream files outside `agent/`; each hook is a
single call or a small config/IPC addition so rebases stay cheap:

| File | Hook |
|---|---|
| `src/main.c` | `agent_init()` / `agent_finish()` and the headless DRM fallback. |
| `include/mango/config/parse.h`, `src/config/option_defs.c`, `binding_parse.c`, `cleanup.c` | `agentlockcolor`, `agentlockrule` parsing and defaults. |
| `include/mango/dispatch/bind.h`, `src/dispatch/bind.c` | `toggle_agent_lock` binding (human only). |
| `include/mango/manage/client.h`, `src/manage/client.c` | `agent_locked` field, red border, `agent_apply_lock_rules()` at map. |
| `src/input/device.c` | Advertise pointer/keyboard caps on headless seats. |
| `src/ipc/ipc.c` | Expose `agent_locked` in `get client`. |

`scripts/check-hooks.sh` counts added `agent_*` call lines outside the agent
module and fails at 100. Keep it green; move logic into `agent/src/agent.c`
instead of growing upstream glue.

## Build and test

```sh
./scripts/apply-patch.sh /path/to/mango
./scripts/build-combined-patch.sh /path/to/mango /tmp/mango-agent-control.patch

cd mcp-mango
go vet ./...
go build -o mcp-mango .
./test/e2e.sh        # headless; needs foot + ImageMagick convert

../scripts/check-hooks.sh
```
