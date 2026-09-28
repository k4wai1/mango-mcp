# mango-mcp-server — MCP para MangoWC + Jev

Servidor MCP en Rust que controla MangoWC (compositor Wayland, wlroots) y delega decisiones a Jev (TypeSafe System One) vía OpenRouter. Corre dentro de una sesión MangoWC viva y expone ventanas, accesibilidad (AT-SPI) y entrada por MCP.

El repo es autocontenido: el servidor vive en `mango-mcp-server/`, las fuentes vendored del compositor en `src/` (solo referencia, no hace falta recompilar si el sistema ya trae MangoWC).

## Arranque rápido (sesión MangoWC viva)

```bash
cd mango-mcp  # raíz del repo
# 1) key de Jev (nunca en git; ver .env.example):
cp .env.example .env  # y pon tu OPENROUTER_API_KEY
chmod 600 .env

# 2) dependencias de accesibilidad + entrada (Debian):
sudo apt install -y at-spi2-core python3-pyatspi wtype ydotool wl-clipboard
# ydotoold como root (ver AGENTS.md: servicio systemd)

# 3) compilar servidor (CARGO_BUILD_JOBS=1 en máquinas pequeñas)
cd mango-mcp-server
CARGO_BUILD_JOBS=1 cargo build --release

# 4) arrancar (MANGO_INSTANCE_SIGNATURE ya lo exporta el compositor;
#    puerto derivado timestamp_ms%10000+50000 si no se setea PORT)
PORT=51234 ./target/release/mango-mcp-server
# o: ./start-mcp.sh 51234

# 5) checks
curl http://127.0.0.1:$PORT/health
curl -N http://127.0.0.1:$PORT/sse
```

`setup.sh user` compila MangoWC + wlroots + scenefx desde `src/` (solo si tu
sistema no los trae; ver AGENTS.md para versiones).

## Nota histórica: headless sin GPU (2026-09-27)

El proyecto nació contra un servidor sin render node, donde MangoWC no
arranca (`scenefx fx_renderer` exige `EGL_EXT_image_dma_buf_import` y el
swrast viejo no la expone). Todo lo verificado abajo es contra compositor
vivo; el modo headless queda como vía no verificada.

NOTA xwayland: si compilas mangowc desde `src/` y tu wlroots no trae X,
usa `-Dxwayland=disabled` en `setup.sh` (necesitarías `libxcb-xkb-dev` +
`libxcb-errors-dev` para reactivarlo).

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

## opencode.json (local)

```json
{
  "mcp": {
    "mango": {"type": "remote", "url": "http://127.0.0.1:51234/mcp"}
  }
}
```
Ajusta el puerto al impreso (`PORT=...`). Para SSE debug usa `/sse`.

## Matriz inicial (sin compositor, histórica)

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
- Los pendientes de entonces (`focus_window` real, `ask_jev` con key) se
  resolvieron en la verificación local (ver abajo).

## Verificación local (2026-09-27, laptop Debian 13 + MangoWC 0.14.4)

Entorno: sesión `wayland` (`wayland-0`, `XDG_CURRENT_DESKTOP=mango`),
Intel HD 2000 con Mesa 25.0.7 acelerado, `/dev/dri/card0 + renderD128`.
`mango 0.14.4` ya instalado en `/usr/local/bin` (wlroots 0.19 + scenefx 0.4).
**No se recompiló MangoWC ni Mesa**: se trabaja contra el compositor vivo
de la sesión.

### Compatibilidad mmsg 0.14.4 vs 0.17.3

| Aspecto | 0.17.3 (fuentes en `src/`) | 0.14.4 (binario de sistema) |
|---|---|---|
| MangoWC | compilado contra wlroots 0.20 + scenefx 0.5 | preinstalado, wlroots 0.19 + scenefx 0.4 |
| `get all-clients` | array JSON pelado | objeto `{"clients":[...]}` (ver fix) |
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
cd mango-mcp  # raíz del repo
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
18 tools: ventanas (`list_windows`, `focus_window`, `move_to_tag`,
`switch_tag`, `set_fullscreen`, …) + AT-SPI (`get_window_content`,
`get_accessible_tree_summary`, `invoke_accessible_action`, `get_window_text`)
+ entrada (`send_keys`, `click_at` verificado a efecto) + Jev
(`ask_jev`, `ask_jev_plan`, `ask_jev_verify`, `ask_jev_choose_element`).
Flujo verificado: Brave a tag 3 en fullscreen solo con tools MCP
(`logs/brave-tag3-fullscreen.json`).

Verificado:
- Brave: árbol real, 297 elementos, `press` en `New Tab` → pestaña nueva.
  Flujo Jev autónomo completo (`logs/calc-jev/brave-newtab-flow.json`):
  plan 0.99 → choose 1.0 → invoke true → verify noul 0.83.
- `click_at` con atribución de efecto (`logs/calc-accessible/clickat-verified.json`):
  `verified:true` — coordenadas desde geometría AT-SPI, autocalibración 2x
  (aterriza a 1px), click izquierdo `0xC0`, pestaña nueva 2→3 en el árbol.
  Sin efecto observable → `verified:false` honesto (detecta clicks en tags
  ocultos: no hay falsos positivos).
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
