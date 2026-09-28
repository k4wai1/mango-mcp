# mango-mcp — ARCHITECTURE

## 1. Objetivo
Servidor MCP que permite a un agente IA controlar MangoWC (Wayland, wlroots) y delegar decisiones rápidas a Jev (TypeSafe, System One) vía OpenRouter, con contexto conservado entre llamadas. Corre dentro de una sesión MangoWC viva. Lectura de GUI solo vía AT-SPI (sin OCR ni screenshots); entrada vía AT-SPI/wtype/ydotool.

## 2. Hallazgos (corrigen el prompt original)
- **mmsg standalone (`-g -c`, `-d`) está deprecado.** El repo `DreamMaoMao/mmsg` dice "integrated into mangowc". El `mmsg` actual vive en `mangowc/mmsg/mmsg.c` y usa sintaxis nueva:
  - `mmsg get all-clients | get focusing-client | get client <id> | get version | get all-monitors | get all-tags`
  - `mmsg dispatch focusid,<id> | dispatch killclient | dispatch <func>,args [client,<id>]`
  - `mmsg watch focusing-client | watch all-clients | ...` (stream JSON por líneas, socket `MANGO_INSTANCE_SIGNATURE`)
- El servidor soporta **ambas sintaxis**: intenta nueva primero, fallback a vieja (`mmsg -g -c`, `mmsg -d focusid,<id>`) para installs antiguos.
- **mangowc 0.17.3 (main actual) pide `wlroots-0.20 >=0.20.0` y `scenefx-0.5 >=0.5.0`**, no 0.19.2/0.4.1. Fijamos `wlroots 0.20.2` + `scenefx 0.5`.
- **Jev no es chat.** Endpoint `POST https://openrouter.ai/api/alpha/decisions`, body `{model:"typesafe/jev-1.13", state:Value, questions:{name:{type,instructions,criteria}}}`. Tipos `noul|choice|score`. Responde `{answers:{...}, model_version}`. Model alias con tilde `~typesafe/jev-latest` también válido.
- **rmcp**: usar `StreamableHttpService` (moderno) + endpoint SSE legacy `/sse` para `curl` y debug remoto. Puerto `timestamp_ms % 10000 + 50000`.

## 3. Layout (raíz del repo)
```
mango-mcp/
  setup.sh            # idempotente: root=apt, user=rust+clones+builds en ~/.local (opcional)
  ARCHITECTURE.md     # este archivo
  src/{wlroots,scenefx,mangowc,mmsg,...}  # fuentes vendored (referencia)
  mango-mcp-server/   # crate Rust
    src/{main.rs,mangowc_ipc.rs,jev_client.rs,state.rs,tools.rs,atspi_reader.rs,input.rs}
  .env                # OPENROUTER_API_KEY=... (no commitear, chmod 600; ver .env.example)
  logs/
```

## 4. Estado persistente (server-side)
```rust
struct DesktopState {
  windows: HashMap<i64, KnownWindow>, // id -> {id,title,appid,monitor,pid,last_focus_ms,alive}
  focused_id: Option<i64>,
  focus_history: VecDeque<(i64, u128)>, // (id, timestamp_ms), cap 100
}
struct KnownWindow { id:i64, title:String, appid:String, monitor:String, pid:i64, last_focus_ms:u128, first_seen_ms:u128 }
```
- Cada tool exitosa actualiza `last_focus_ms` / `focused_id` / historial.
- `watch focusing-client` corre en task tokio y actualiza estado en tiempo real.
- `get_window_progress(id)` = `now - first_seen_ms` + `alive = windows.contains(id)` + `is_focused`.

## 5. mangowc_ipc.rs
- `run_mmsg(args: &[&str]) -> Result<String>`: usa `MANGO_INSTANCE_SIGNATURE` del env, timeout 3s, captura stdout.
- `list_windows()`: `mmsg get all-clients` → parse JSON array. Fallback `mmsg -g` / `mmsg -g -c`. Normaliza a `{id,title,appid,monitor,pid}`. Campos reales ipc.c: `id, pid, foreign_toplevel_id, title, appid, monitor, tags, is_xwayland`.
- `get_focused()`: `mmsg get focusing-client`. Si `{"error":"no focused client"}` → `None`. Fallback `mmsg -g -c`.
- `focus_window(id)`: `mmsg dispatch focusid,<id>` (canónico, `focus_by_id` en parse_config.c). Fallback `mmsg -d focusid,<id>` y `mmsg -s -c <id>`. Verifica con `get client <id>` después.
- `get_client(id)`: `mmsg get client <id>`.
- `watch_focus(state: Arc<RwLock<DesktopState>>)`: spawnea `mmsg watch focusing-client`, lee líneas JSON, actualiza estado.

## 6. jev_client.rs
```rust
POST https://openrouter.ai/api/alpha/decisions
Authorization: Bearer $OPENROUTER_API_KEY
{
  "model": "typesafe/jev-1.13",
  "state": { "desktop": {...}, "task": <caller state> },
  "questions": {
    "pick_window": {"type":"choice","instructions":"...","criteria":{"firefox":"Navegador",...}},
    "is_urgent": {"type":"noul","instructions":"...","criteria":{"true":"...","false":"..."}},
    "frustration": {"type":"score","instructions":"...","criteria":["Calm","Frustrated","Very angry"]}
  }
}
```
- Respuesta se reenvía tal cual + `confidence` extraído. Nunca inventa opciones (Jev no genera texto).
- Inyecta siempre `desktop` (ventanas, foco, tiempos) en `state`.

## 7. Tools MCP (rmcp #[tool], 18 en total)
Ventanas (mmsg): `list_windows`, `focus_window` (+`verified`), `get_focused_window`,
`get_window_progress`, `get_desktop_state`, `move_to_tag`, `switch_tag`,
`set_fullscreen` (idempotente, las tres con verificación).
Accesibilidad (AT-SPI, ver `atspi_reader.rs`): `get_window_content`,
`get_accessible_tree_summary`, `invoke_accessible_action`, `get_window_text`.
Entrada (ver `input.rs`): `send_keys` (wtype→ydotool), `click_at` (ydotool,
último recurso).
Jev (ver `jev_client.rs`): `ask_jev`, `ask_jev_plan`, `ask_jev_verify`,
`ask_jev_choose_element` (tipos nativos choice/noul/score; sin key → stub mock).

Transporte: `StreamableHttpService` en `/mcp` + SSE en `/sse`, bind `0.0.0.0:$PORT`. `PORT = timestamp_ms%10000+50000` calculado al arrancar si `PORT` no está seteado. Logs `tracing`.

## 8. Headless (vía no verificada)

```bash
export PATH=$HOME/.local/bin:$PATH
export WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1
export XDG_RUNTIME_DIR=/run/user/$(id -u) MANGO_INSTANCE_SIGNATURE=$XDG_RUNTIME_DIR/mango-...
mango &  # o ./src/mangowc/build/mango
mmsg get all-clients
```
Requiere render node con Mesa que importe dma-buf; sin él, `fx_renderer`
no inicia. Todo lo verificado es contra compositor vivo.

## 9. Riesgos
- Máquinas pequeñas: builds con `-j1`, sin ejemplos. OOM posible → no paralelizar.
- Key: solo en `.env` (chmod 600, en `.gitignore`), nunca en logs.
- AT-SPI: una conexión por tool (leak conocido, ver AGENTS.md); apps fuera
  del bus → error honesto, sin alternativas.
