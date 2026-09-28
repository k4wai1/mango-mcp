# mango-mcp-server — MCP para MangoWC + Jev

Servidor MCP en Rust que controla MangoWC (compositor Wayland, wlroots) y delega decisiones a Jev (TypeSafe System One) vía OpenRouter. Pensado para VPS Debian 12 headless sin GPU.

Todo vive en `~/mango-mcp/` del VPS para no ensuciar el home.

## Arranque rápido (VPS)

```bash
cd ~/mango-mcp
# 1) root una sola vez (pégalo tú con tu password sudo):
sudo ./setup.sh root

# 2) como kirara (sin sudo): wayland 1.26 + drm 2.4.134 + wayland-protocols 1.49
#    + pixman 0.46.4 + xkbcommon 1.12.4 + libinput 1.31.3 + libdisplay-info
#    + wlroots 0.20.2 + scenefx 0.5 + mangowc (todo en ~/.local)
./setup.sh user
. ~/mango-mcp/env.sh  # PATH, LD_LIBRARY_PATH, PKG_CONFIG_PATH, XDG_RUNTIME_DIR, WLR_* headless

# 3) key de Jev (solo en el VPS, nunca en git/chat):
echo 'OPENROUTER_API_KEY=sk-or-v1-...' > ~/mango-mcp/.env
chmod 600 ~/mango-mcp/.env

# 4) compilar servidor
cd ~/mango-mcp/mango-mcp-server
CARGO_BUILD_JOBS=1 cargo build --release

# 5) arrancar (puerto derivado si no se setea PORT)
PORT=51234 ./target/release/mango-mcp-server
# o: ./target/release/mango-mcp-server  (imprime PORT=5xxxx calculado como timestamp_ms%10000+50000)

# 6) checks
curl http://127.0.0.1:$PORT/health
curl -N http://127.0.0.1:$PORT/sse
```

## Headless MangoWC — LIMITACIÓN CONOCIDA en este VPS (2026-09-27)

`mango` + `mmsg` compilan e instalan OK, pero el compositor **no arranca** en este
VPS concreto:

- GPU: Cirrus Logic GD 5446 emulada, `/dev/dri` solo tiene `card0` (sin
  `renderD128`, sin render node) y `kirara` no está en el grupo `video`.
- `WLR_RENDERER_FORCE_SOFTWARE=1` logra EGL surfaceless con swrast (Mesa 22.3),
  pero `scenefx fx_renderer` exige `EGL_EXT_image_dma_buf_import` y el swrast de
  Mesa 22.3 no la expone → `Failed to create the FX renderer`.
- Vías de salida (no probadas aquí): VPS con GPU/virtio-gpu real, Mesa más nuevo
  (trixie/backports ≥24.x cuyo swrast sí importa dma-buf), o `vkms` con root.
  En tu PC con MangoWC real funciona directo.

Intento de arranque (referencia, falla en `couldn't create renderer`):
```bash
. ~/mango-mcp/env.sh
export WLR_RENDERER_FORCE_SOFTWARE=1
mango &
sleep 2
mmsg get version          # connection refused: el compositor murió
mmsg get all-clients
mmsg get focusing-client
WAYLAND_DISPLAY=wayland-1 foot &
```

NOTA xwayland: `mangowc` se compiló con `-Dxwayland=disabled` porque el wlroots
local se configuró sin X (faltaba `xcb-xkb` en ese momento). Para reactivarlo:
`sudo apt install -y libxcb-xkb-dev libxcb-errors-dev`, borra
`src/wlroots/build` + `~/.local/{include/wlroots-0.20,lib/libwlroots*,lib/pkgconfig/wlroots*}`,
cambia `-Dxwayland=disabled` en `setup.sh` y relanza `./setup.sh user`.

## Tools MCP (`POST /mcp`, Streamable HTTP; debug `GET /sse`)

- `list_windows()` → `{windows:[{id,title,app_id,monitor,pid,focused}]}`
- `focus_window({window_id})` → usa `mmsg dispatch focusid,<id>`
- `get_focused_window()` → `{window|null}`
- `get_window_progress({window_id})` → `{alive, active_secs, is_focused}`
- `get_desktop_state()` → `{windows, focused_id, history, ts_ms}`
- `ask_jev({state, questions})` → inyecta `desktop` en `state` y llama `POST https://openrouter.ai/api/alpha/decisions` con `model:"typesafe/jev-1.13"`. Sin key devuelve `{mock:true,...}`.

Ejemplo `ask_jev`:
```json
{
  "state": "Ventanas: firefox(activa,2min), terminal(3min)",
  "questions": {
    "pick": {"type":"choice","instructions":"¿Qué ventana enfocar para ver logs?","criteria":{"firefox":"Navegador","terminal":"Terminal"}},
    "urgent": {"type":"noul","instructions":"¿Hay urgencia en `task`?","criteria":{"true":"Urgencia explícita","false":"Sin urgencia"}}
  }
}
```

## opencode.json (remoto)

```json
{
  "mcp": {
    "mango": {"type": "remote", "url": "http://107.173.248.231:51234/mcp"}
  }
}
```
Ajusta el puerto al impreso (`PORT=...`). Para SSE debug usa `/sse`.

## Matriz verificada (2026-09-27, VPS sin compositor vivo)

- `GET /health` → `mango-mcp-server ok` ✓
- `GET /sse` → evento `info` con `mcp_path:/mcp` ✓
- `POST /mcp initialize` → `protocolVersion 2025-06-18` + `capabilities.tools` ✓
- `POST /mcp tools/list` → las 6 tools con schemas ✓
- `tools/call get_desktop_state` → `{windows:[], focused_id:null, ...}` ✓
- `tools/call ask_jev` sin key → `{mock:true, state_sent:{desktop,task}}` ✓
- `tools/call list_windows` sin compositor → error JSON controlado de mmsg
  (sin crash; con `PATH` correcto responde `MANGO_INSTANCE_SIGNATURE is not set`) ✓
- `cargo test` ok, `cargo clippy --all-targets -- -D warnings` limpio ✓
- `mango`/`mmsg` instalados en `~/.local/bin`, `mmsg --help` OK ✓
- Pendiente (requiere compositor vivo o key): `focus_window` contra ventana real,
  `ask_jev` contra OpenRouter con `OPENROUTER_API_KEY` real.

## Verificación local (2026-09-27, laptop Debian 13 + MangoWC 0.14.4)

Entorno: sesión `wayland` (`wayland-0`, `XDG_CURRENT_DESKTOP=mango`),
Intel HD 2000 con Mesa 25.0.7 acelerado, `/dev/dri/card0 + renderD128`
(el VPS no tenía render node). `mango 0.14.4` ya instalado en
`/usr/local/bin` (wlroots 0.19 + scenefx 0.4). **No se recompiló
MangoWC ni Mesa**: se trabaja contra el compositor vivo de la sesión.

### Diferencias VPS vs local

| Aspecto | VPS (Debian 12) | Local (Debian 13) |
|---|---|---|
| MangoWC | 0.17.3 (compilado, `~/.local`) | 0.14.4 (`/usr/local/bin`, preinstalado) |
| `get all-clients` | array JSON pelado | objeto `{"clients":[...]}` (ver fix) |
| GPU / render node | Cirrus, sin renderD128 → fx_renderer muere | Intel + renderD128, compositor vivo |
| Mesa | 22.3 (luego 25 en `/opt`) | 25.0.7 del sistema (no tocar) |
| Servidor MCP | verificado sin compositor | verificado contra compositor vivo |

### Fix de compatibilidad 0.14.4 (`mango-mcp-server/src/mangowc_ipc.rs`)

1. `parse_clients` acepta array pelado (0.17.3) **y**
   `{"clients":[...]}` (0.14.4). Sin esto, `list_windows()` devolvía basura.
2. `list_windows_raw` rechaza `{"error":"unknown command"}` aunque `mmsg`
   salga con exit 0 (pasa con flags viejos `-g` en binario nuevo).
3. `state.rs`: `secs_since_focus` es `-1.0` si la ventana nunca tuvo foco
   (antes salía un valor gigante por `now - 0`).

### Arranque local (dentro de la sesión Mango, sin TTY ni anidado)

```bash
cd /home/luis/Mango-mcp
set -a; . ./.env; set +a          # OPENROUTER_API_KEY (chmod 600, no commitear)
export PORT=51234                 # si no, puerto derivado timestamp_ms%10000+50000
export MANGO_INSTANCE_SIGNATURE=/run/user/1000/mango-*.sock  # ya lo pone el compositor
./mango-mcp-server/target/release/mango-mcp-server >> logs/local-mcp-51234.log 2>&1 &
curl http://127.0.0.1:51234/health
curl -N http://127.0.0.1:51234/sse
```

OJO: `pkill -f mango-mcp-server` se mata a sí mismo (el patrón coincide con
su propia línea de comando). Usa `pkill -x` o mata por PID.

### Matriz verificada local (2026-09-27, compositor vivo)

- `GET /health` → `mango-mcp-server ok` ✓
- `GET /sse` → evento `info` con `mcp_path:/mcp` ✓
- `POST /mcp initialize` → `protocolVersion 2025-06-18` ✓
- `POST /mcp tools/list` → 6/6 tools ✓
- `tools/call list_windows` → 5 ventanas reales
  (foot 22, pcmanfm 3, brave 2, kitty 1, protonvpn 4). `foot` lanzado con
  `setsid nohup foot &` apareció dinámicamente (id 22) ✓
- `tools/call focus_window {window_id:22}` → `{ok:true}`,
  `get_focused_window` → id 22 ✓
- `tools/call get_window_progress {window_id:22}` →
  `{alive:true, active_secs:8.245, is_focused:true}` ✓
- `tools/call ask_jev` con key real → respuesta estructurada parseada
  (ver contrato abajo) ✓ (`logs/local-jev-request-101.json`,
  `logs/local-jev-response-101.json`, `logs/local-focus-test.json`)

Quirk conocido (0.14.4): `dispatch focusid,<id>` entre tags no siempre
conmuta el foco aunque devuelva `{"success":true}`. Intra-tag verificado OK.

### Contrato `ask_jev` (ejemplo real local)

Request (`tools/call`):
```json
{
  "state": "Ventanas: foot(activa), brave, kitty, pcmanfm, protonvpn. Foco actual: foot (id 22). Tiempo activa foot: 8s",
  "questions": {
    "pick_window": {"type": "choice", "instructions": "Which window should be focused to continue coding work?", "criteria": {"foot": "Terminal", "brave": "Browser", "kitty": "Terminal with agent", "pcmanfm": "File manager"}},
    "is_urgent": {"type": "noul", "instructions": "The task requires immediate action", "criteria": {"true": "Explicit urgency", "false": "No urgency expressed"}}
  }
}
```

Response (OpenRouter `typesafe/jev-1.13-20260917`, provider TypeSafe,
coste $0.0000486, 1157 in / 69 out; el servidor lo reenvía en
`structuredContent`):
```json
{
  "answers": {
    "pick_window": {"choice": "foot", "confidence": 0.9, "probabilities": {"foot": 0.93, "kitty": 0.07, "brave": 0, "pcmanfm": 0}, "type": "choice"},
    "is_urgent": {"noul": 0.06, "type": "noul"}
  },
  "id": "gen-dec-1790542082-fV3BkVLU855XdFj3F6wR",
  "model": "typesafe/jev-1.13-20260917"
}
```

## Pivote a accesibilidad pura (2026-09-27, noche — local)

AT-SPI es la única fuente de lectura. Sin OCR, sin screenshots.
15 tools: las 6 anteriores + `get_window_content`,
`get_accessible_tree_summary`, `invoke_accessible_action`, `send_keys`
(wtype→ydotool), `click_at` (ydotool, último recurso), `get_window_text`,
`ask_jev_plan`, `ask_jev_verify`, `ask_jev_choose_element`.

Verificado:
- Brave: árbol real, 297 elementos, `press` en `New Tab` → pestaña nueva.
  Flujo Jev autónomo completo (`logs/calc-jev/brave-newtab-flow.json`):
  plan 0.99 → choose 1.0 → invoke true → verify noul 0.83.
- Calculadora: `2+3=` por `send_keys` en gnome-calculator → display `5`
  (confirmación visual humana; el árbol no expone el display).
- `ydotoold` como servicio systemd (ver AGENTS.md).
- kcalc expone 69 botones pero sus instancias mueren en minutos: no apta
  para tests automatizados (ver AGENTS.md).

Limitaciones conocidas: apps fuera del bus (terminales, pcmanfm-qt sin
flag) → `accessible:false + can_continue:false`, sin alternativas.
Electron sin `--force-renderer-accessibility`, Flatpak, canvas: igual.
GTK lanzadas desde shell pelada se registran a medias o nada.

## Calidad

```bash
cargo test; CARGO_BUILD_JOBS=1 cargo clippy -- -D warnings
```
