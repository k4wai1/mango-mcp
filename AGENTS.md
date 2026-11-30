# AGENTS.md — mango-mcp

Guidance for AI agents and contributors working on this repository.

## What this repository ships

- `mango-agent-control.patch` — minimal C patch for MangoWC (upstream `f81ab5f`).
- `mcp-mango/` — Go MCP server (stdio JSON-RPC; NDJSON over the agent socket).
- `README.md` / `README.es.md` — user documentation.

## Conventions

- Keep the compositor patch small and rebase-friendly. Do not commit vendored
  `src/` checkouts; the patch is the compositor deliverable.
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

The patch touches nine upstream files outside `src/agent/`; each hook is a
single call or a small config/IPC addition so rebases stay cheap:

| File | Hook |
|---|---|
| `src/main.c` | `agent_init()` / `agent_finish()` and the headless DRM fallback. |
| `src/config/parse_config.c` + header | `agentlockcolor`, `agentlockrule` parsing and defaults. |
| `src/dispatch/bind.c` + header | `toggle_agent_lock` binding (human only). |
| `src/manage/client.c` + header | `agent_locked` field, red border, `agent_apply_lock_rules()` at map. |
| `src/input/device.c` | Advertise pointer/keyboard caps on headless seats. |
| `src/ipc/ipc.c` | Expose `agent_locked` in `get client`. |

`scripts/check-hooks.sh` counts added `agent_*` call lines outside the agent
module and fails at 100. Keep it green; move logic into `src/agent/agent.c`
instead of growing upstream glue.

## Build and test

```sh
cd mcp-mango
go vet ./...
go build -o mcp-mango .
./test/e2e.sh        # headless; needs foot + ImageMagick convert

../scripts/check-hooks.sh
```
