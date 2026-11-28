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

## Build and test

```sh
cd mcp-mango
go vet ./...
go build -o mcp-mango .
./test/e2e.sh        # headless; needs foot + ImageMagick convert
```
