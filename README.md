# mango-mcp

**Computer-use for Wayland: a lightweight MCP server that lets an AI agent see and control a MangoWC desktop.**

[![Go](https://img.shields.io/badge/Go-1.24+-00ADD8?logo=go&logoColor=white)](https://go.dev)
[![C / wlroots](https://img.shields.io/badge/C-wlroots-283593?logo=c&logoColor=white)](https://gitlab.freedesktop.org/wlroots/wlroots)
[![MCP](https://img.shields.io/badge/MCP-Model%20Context%20Protocol-6E56CF)](https://modelcontextprotocol.io)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)

[Leer en Español](README.es.md)

## Why this exists

Wayland deliberately isolates clients: there is no X11-style global screen grab or synthetic input, and portals plus `ydotool`/`uinput` are fragile, permission-heavy or blind. mango-mcp takes a different route: a tiny patch inside the MangoWC compositor exposes a `0600` Unix socket with exactly the primitives an agent needs (list and focus windows, inject pointer and keyboard, capture a monitor or window, mask locked windows), while the heavy lifting — AT-SPI2 traversal, image resizing and encoding, clipboard — stays in a Go MCP server that runs on demand. The result is fast, memory-light and auditable.

## Key Features

- **Low overhead** — the compositor side is ~1.7k lines of C; the MCP server added ~108 MiB RSS in headless tests, and nothing runs unless a tool is called.
- **Hard security at the compositor (`agent_locked`)** — a human binds `Super+Shift+L` to lock the focused window. It gets a red border, the agent gets `ERR_AGENT_LOCKED`, and captures paint it black (`srgb(0,0,0)`). The agent can never unlock it.
- **Hybrid AT-SPI2 + multimodal vision** — read labels, roles and text from the accessibility tree and fall back to `capture_screen` when an app exposes nothing. No OCR/Tesseract bloat.
- **Window-relative coordinates that just work** — `capture_screen` reports `origin_x/origin_y`, `original_w/h`, `captured_w/h` and `scale`; `mouse_*` accepts `window_id` plus image pixels and rescales automatically, even when the image was downscaled.
- **Tested headless (no GPU) and on a real desktop with XWayland.**

## Architecture

```mermaid
flowchart LR
    A["LLM / MCP client"] <-->|"stdio · JSON-RPC"| B["mcp-mango<br/>(Go)"]
    B <-->|"NDJSON JSON-RPC<br/>$XDG_RUNTIME_DIR/mango-agent.sock · 0600"| C["MangoWC + agent patch<br/>(C / wlroots)"]
    C --> D["Wayland clients<br/>GTK · Qt · Chromium"]
    B -.->|"AT-SPI2 over D-Bus"| D
```

The C patch only dispatches: it validates the request, injects input through wlroots and renders captures. Everything expensive stays in the Go process, so the compositor keeps its normal latency and memory profile.

## Quick Start

### 1. Patch and build MangoWC

```sh
git clone https://github.com/mangowm/mango
cd mango
git checkout f81ab5f
git apply /path/to/mango-agent-control.patch
meson setup build --buildtype=release
ninja -C build
sudo ninja -C build install
```

### 2. Configure the human lock shortcut

Add to `~/.config/mango/config.conf`:

```ini
bind=SUPER,Shift,l,toggle_agent_lock,
agentlockcolor=#e01b24
```

For AT-SPI2 support (optional, recommended):

```sh
gsettings set org.gnome.desktop.interface toolkit-accessibility true
```

Restart MangoWC so the new binary and config take effect. The socket appears at `$XDG_RUNTIME_DIR/mango-agent.sock` with mode `0600`.

### 3. Build and register mcp-mango

```sh
cd mcp-mango
go build -o mcp-mango .
```

OpenCode (`~/.config/opencode/opencode.json`):

```json
{
  "mcp": {
    "mango": {
      "type": "local",
      "command": ["/path/to/mcp-mango/mcp-mango"],
      "environment": { "MANGO_AGENT_SOCKET": "/run/user/1000/mango-agent.sock" }
    }
  }
}
```

Generic MCP clients:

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

## MCP Tools Reference

| Category | Tool | What it does |
|---|---|---|
| Window & Workspace | `desktop_state` | Monitors, active tags, layout, cursor and focused window id. |
| | `list_windows` | Every window with id, app_id, title, pid, tags, geometry and lock state. |
| | `window_action` | focus, close, minimize, maximize, fullscreen, move, resize or move_to_tag. |
| | `workspace_action` | switch_tag, set_layout, exec, swap windows or focus_monitor. |
| Vision | `capture_screen` | Full screen, region or window capture with coordinate metadata; locked windows are painted black. |
| Accessibility / UI | `get_ui_tree` | AT-SPI2 elements: role, name, text and window-relative bounds. |
| | `extract_text` | Visible text from a window via AT-SPI2. |
| | `click_element` | Click the centre of an element returned by `get_ui_tree`. |
| | `find_and_click_text` | Find text in the AT-SPI2 tree and click it. |
| Mouse | `mouse_move` | Move the pointer to global or window-relative coordinates. |
| | `mouse_click` | Left/right/middle click, double or triple. |
| | `mouse_drag` | Press, drag and release between two points. |
| | `mouse_scroll` | Vertical and/or horizontal scroll at a point or window. |
| Keyboard | `type_text` | Type arbitrary UTF-8 text into a window. |
| | `press_keys` | Send key combinations such as `ctrl+c`, `alt+Tab` or `Return`. |
| Clipboard | `clipboard_get` | Read the Wayland clipboard as text. |
| | `clipboard_set` | Write text to the Wayland clipboard. |
| Security & Wait | `get_lock_status` | List windows protected by the human lock. |
| | `wait_for` | Wait for a window, title/appid or AT-SPI2 text. |

## Security Model (`agent_locked`)

`agent_locked` is a per-window flag owned by the human. When it is set:

- the compositor refuses every agent action on that window with `ERR_AGENT_LOCKED` (focus, move, click, keys, clipboard while focused and capture);
- the window is drawn with `agentlockcolor` (red by default) so the human always sees it;
- `capture_screen` paints the window black (`srgb(0,0,0)`), so its pixels never reach the model.

The flag is toggled only by the `toggle_agent_lock` binding inside the compositor. There is no unlock method on the agent socket, so a misbehaving agent cannot lift it.

## Testing

```sh
cd mcp-mango
./test/e2e.sh
```

The E2E test starts a private headless MangoWC, opens two `foot` windows, drives the MCP server over stdio, and verifies the human lock path (`ERR_AGENT_LOCKED` plus a black capture). Requirements: `foot` and ImageMagick `convert`. Set `MANGO_BIN=/path/to/patched/mango` if the binary is not in the repository build tree.

## License

GNU GPL v3 or later — see [LICENSE](LICENSE).
