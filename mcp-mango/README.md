# mcp-mango

Go MCP server for [mango-mcp](../README.md). It speaks stdio JSON-RPC to the MCP
client and NDJSON JSON-RPC to the patched MangoWC agent socket.

User documentation — install, tools and security model:
[English](../README.md) · [Español](../README.es.md).

## Layout

- `main.go`, `server.go`, `registry.go` — MCP transport and tool registration.
- `mango.go` — NDJSON client for `$XDG_RUNTIME_DIR/mango-agent.sock`.
- `core.go`, `input*.go`, `capture*.go`, `clipboard*.go`, `wait*.go` — tools.
- `a11y*.go` — AT-SPI2 traversal over D-Bus.
- `capture_transform.go` — maps capture pixels to window-relative coordinates.
- `test/e2e.sh`, `test/e2e.py` — headless end-to-end test.

## Build

```sh
go vet ./...
go build -o mcp-mango .
```

## Register

The MCP client launches the binary. It reads `MANGO_AGENT_SOCKET` or defaults to
`$XDG_RUNTIME_DIR/mango-agent.sock`.

```json
{
  "mcpServers": {
    "mango": {
      "command": "/path/to/mcp-mango/mcp-mango",
      "env": { "MANGO_AGENT_SOCKET": "/run/user/1000/mango-agent.sock" }
    }
  }
}
```

## Test

```sh
./test/e2e.sh
```

Requires `foot` and ImageMagick `convert`. Set `MANGO_BIN` to a patched `mango`
if it is not in `../src/mangowc/build/`.

## Runtime helpers

Optional: `cwebp` (WebP encoding) and `wl-copy`/`wl-paste` (clipboard). Missing
helpers are reported per call, never fatal.
