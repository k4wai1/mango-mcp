# mango-agent-control

Minimal agent-control layer for [MangoWC](https://github.com/mangowm/mango):
a tiny Unix-socket patch for the compositor plus a Go MCP server that exposes
computer-use tools to an LLM.

## Components

- `mango-agent-control.patch` — applies to `mangowm/mango` commit `f81ab5f`.
  It adds a 0600 NDJSON JSON-RPC socket at `$XDG_RUNTIME_DIR/mango-agent.sock`,
  a per-window `agent_locked` flag, the `toggle_agent_lock` keybinding and an
  optional `agentlockcolor` border.
- `mcp-mango/` — Go MCP server (stdio JSON-RPC). It talks to the socket and
  performs AT-SPI2, image resizing/compression and clipboard work only
  when a tool is invoked.
- `mcp-mango/test/e2e.sh` — headless end-to-end test (no GPU required).

## Security model

`agent_locked` is owned by the human. The agent socket can read it but can
never clear it: there is no unlock method. While a window is locked the socket
rejects focus, move, resize, close, keyboard/mouse injection and single-window
capture with `ERR_AGENT_LOCKED`. Full/region captures paint every locked window
rectangle black. Only the human keybinding (`toggle_agent_lock`) can change it.

## Build the compositor

System dependencies (Debian/Ubuntu): `meson ninja-build pkg-config gcc
libwayland-dev wayland-protocols libdrm-dev libxkbcommon-dev libinput-dev
libpixman-1-dev libcairo2-dev libpango1.0-dev libcjson-dev libpcre2-dev
libseat-dev libdisplay-info-dev libgbm-dev libegl-dev libgles-dev`.
wlroots 0.20.2 and scenefx 0.5 must be available via `pkg-config`.

```sh
git clone https://github.com/mangowm/mango.git
cd mango
git checkout f81ab5f
git apply /path/to/mango-agent-control.patch
meson setup build -Dxwayland=disabled --buildtype=release
ninja -C build
```

On a headless box with no DRM render node the patch falls back to any
`/dev/dri` node (or `MANGO_AGENT_DRM_DEVICE`) so GBM/EGL can still allocate
buffers. `WLR_BACKENDS=headless WLR_RENDERER_ALLOW_SOFTWARE=1
WLR_NO_HARDWARE_CURSORS=1` runs the compositor without a display.

## Configure the lock keybinding

Add to `~/.config/mango/config.conf` (the action also accepts
`toggleagentlock`):

```ini
bind=SUPER,Shift,l,toggle_agent_lock,
agentlockcolor=#e01b24
```

`agentlockcolor` is optional; the default is a distinct red border. The socket
never exposes a way to clear `agent_locked`.

## Agent socket protocol

`$XDG_RUNTIME_DIR/mango-agent.sock` (mode 0600) speaks one JSON object per
line:

```json
{"id":1,"method":"list_windows","params":{}}
{"id":1,"ok":true,"result":{"windows":[...]}}
{"id":2,"ok":false,"error":{"code":"ERR_AGENT_LOCKED","message":"..."}}
```

Methods: `ping`, `get_state`, `list_windows`, `window_action`,
`workspace_action`, `input_mouse`, `input_keyboard`, `capture`,
`get_lock_status`. `capture` writes a PPM file and returns
`{path,width,height,format:"ppm",monitor}`; the MCP server converts it and
deletes the temporary file. The socket has no `unlock` method.

## MCP server

```sh
cd mcp-mango
go build -o mcp-mango .
```

Optional runtime helpers are used only when a tool needs them: `cwebp`
(WebP encoding) and `wl-copy`/`wl-paste` (clipboard). A missing helper is
reported in the tool result, never fatal. Text extraction is AT-SPI2 only;
when an app exposes no accessibility text, use `capture_screen` for
multimodal vision.

Register it with OpenCode in `~/.config/opencode/opencode.json`:

```json
{
  "mcp": {
    "mango": {
      "type": "local",
      "command": ["/home/luis/Mango-mcp/mcp-mango/mcp-mango"],
      "environment": { "MANGO_AGENT_SOCKET": "/run/user/1000/mango-agent.sock" }
    }
  }
}
```

Generic MCP clients (Claude Desktop style):

```json
{
  "mcpServers": {
    "mango": {
      "command": "/home/luis/Mango-mcp/mcp-mango/mcp-mango",
      "env": { "MANGO_AGENT_SOCKET": "/run/user/1000/mango-agent.sock" }
    }
  }
}
```

## Tools

`desktop_state`, `list_windows`, `window_action`, `workspace_action`,
`capture_screen`, `get_ui_tree`, `extract_text`, `click_element`,
`find_and_click_text`, `mouse_move`, `mouse_click`, `mouse_drag`,
`mouse_scroll`, `type_text`, `press_keys`, `clipboard_get`, `clipboard_set`,
`get_lock_status`, `wait_for`.

`capture_screen` supports `mode=full|region|window`, `max_width`,
`format=webp|jpeg` and `quality`; locked windows are always painted black.
`mode=window` raises/focuses the target first and forces a fresh scene commit,
so overlapping or stale frames do not leak into the crop.

Ergonomics added after real-app testing:

- `press_keys` accepts a string (`"ctrl+c"`) or an array (`["ctrl","c"]`) and
  normalizes common aliases (`Enter`→`Return`, `Esc`→`Escape`,
  `Backspace`→`BackSpace`, `PgUp`/`PgDn`, `Win`/`Cmd`→`super`).
- `wait_for` matches `appid` and `title_contains` by case-insensitive substring
  (e.g. `appid="brave"` matches `brave-browser`).
- `mouse_scroll` scales small deltas to whole wheel notches so terminals such
  as Alacritty actually scroll.
- `window_action move/resize` clamps floating geometry to the monitor by
  default (`clamp:false` to opt out), keeping windows on screen.
- `get_ui_tree`/`extract_text` report why AT-SPI2 failed (no bus vs. no matching
  app, with the list of registered apps) and fall back to matching by
  `appid`/title when the PID lookup misses.

## Headless end-to-end test

```sh
./mcp-mango/test/e2e.sh
```

The script starts a private headless compositor, opens two `foot` windows,
drives the MCP server over stdio (typing, move/resize, click, capture), then
locks a window through `mmsg dispatch toggle_agent_lock` — the human control
path, never the agent socket — and verifies `ERR_AGENT_LOCKED` plus the black
capture mask. It prints compositor RSS before and after. Requirements: `foot`
and ImageMagick `convert`.






