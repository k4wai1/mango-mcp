# mango-mcp — ARCHITECTURE

## 1. Objetivo
Servidor MCP que permite a un agente IA controlar MangoWC (Wayland, wlroots) y delegar decisiones rápidas a Jev (TypeSafe, System One) vía OpenRouter, con contexto conservado entre llamadas. Corre headless en VPS Debian 12 sin GPU.

## 2. Hallazgos (corrigen el prompt original)
- **mmsg standalone (`-g -c`, `-d`) está deprecado.** El repo `DreamMaoMao/mmsg` dice "integrated into mangowc". El `mmsg` actual vive en `mangowc/mmsg/mmsg.c` y usa sintaxis nueva:
  - `mmsg get all-clients | get focusing-client | get client <id> | get version | get all-monitors | get all-tags`
  - `mmsg dispatch focusid,<id> | dispatch killclient | dispatch <func>,args [client,<id>]`
  - `mmsg watch focusing-client | watch all-clients | ...` (stream JSON por líneas, socket `MANGO_INSTANCE_SIGNATURE`)
- El servidor soporta **ambas sintaxis**: intenta nueva primero, fallback a vieja (`mmsg -g -c`, `mmsg -d focusid,<id>`) para installs antiguos.
- **mangowc 0.17.3 (main actual) pide `wlroots-0.20 >=0.20.0` y `scenefx-0.5 >=0.5.0`**, no 0.19.2/0.4.1. Fijamos `wlroots 0.20.2` + `scenefx 0.5`.
- **Jev no es chat.** Endpoint `POST https://openrouter.ai/api/alpha/decisions`, body `{model:"typesafe/jev-1.13", state:Value, questions:{name:{type,instructions,criteria}}}`. Tipos `noul|choice|score`. Responde `{answers:{...}, model_version}`. Model alias con tilde `~typesafe/jev-latest` también válido.
- **rmcp**: usar `StreamableHttpService` (moderno) + endpoint SSE legacy `/sse` para `curl` y debug remoto. Puerto `timestamp_ms % 10000 + 50000`.

## 3. Layout en VPS
```
/home/kirara/mango-mcp/
  setup.sh            # idempotente: root=apt, user=rust+clones+builds en ~/.local
  ARCHITECTURE.md     # este archivo
  src/{wlroots,scenefx,mangowc,mmsg}  # clones
  mango-mcp-server/   # crate Rust (cargo new)
    src/{main.rs,mangowc_ipc.rs,jev_client.rs,state.rs,tools.rs}
  .env                # OPENROUTER_API_KEY=... (no commitear, chmod 600)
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

## 7. Tools MCP (rmcp #[tool])
1. `list_windows() -> {windows:[{id,title,app_id,monitor,secs_since_focus,focused}]}`.
2. `focus_window(window_id:i64) -> {ok, focused:{...}}`.
3. `get_focused_window() -> {window|null}`.
4. `get_window_progress(window_id) -> {alive, active_secs, is_focused}`.
5. `ask_jev(state:Value, questions:Map) -> {answers, model_version}`.
6. `get_desktop_state() -> {windows, focused_id, history, ts_ms}` — formato para el modelo principal.

Transporte: `StreamableHttpService` en `/mcp` + SSE en `/sse`, bind `0.0.0.0:$PORT`. `PORT = timestamp_ms%10000+50000` calculado al arrancar si `PORT` no está seteado. Logs `tracing`.

## 8. Headless
```bash
export PATH=$HOME/.local/bin:$PATH
export WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1
export XDG_RUNTIME_DIR=/run/user/$(id -u) MANGO_INSTANCE_SIGNATURE=$XDG_RUNTIME_DIR/mango-...
mango &  # o ./src/mangowc/build/mango
mmsg get all-clients
WAYLAND_DISPLAY=wayland-1 foot &
```

## 9. Riesgos
- VPS 1CPU/1GB: builds con `-j1`, sin ejemplos. OOM posible → usar swap existente, no paralelizar.
- `foot` puede no arrancar headless → fallback `weston-terminal` / cliente mínimo `wayland-info`.
- Firewall: abrir `$PORT` (ufw/iptables) para SSE remoto.
- Key: solo en `~/mango-mcp/.env` chmod 600, nunca en logs.
