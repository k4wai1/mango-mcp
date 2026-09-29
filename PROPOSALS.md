# PROPOSALS.md — acciones MangoWC por exponer al agente

Inventario 2026-09-27: MangoWC expone ~85 funciones `dispatch` + 13 tipos
`get` + 11 `watch` (fuente: `src/mangowc/src/config/parse_config.c`,
`src/mangowc/mmsg/mmsg.c`; verificado en vivo contra 0.14.4).
El MCP cubre 18 tools. Esto es lo que falta, priorizado.

Convención para toda tool nueva: respuesta con `verified` explícito
(patrón establecido en `click_at`/`set_fullscreen`/`focus_window`).
Sintaxis siempre nueva (`dispatch …`); la vieja (`mmsg -s …`) devuelve
`{"error":"unknown command"}` con exit 0 en 0.14.4.

## P0 — ciclo de vida de ventanas

1. `spawn_window(command, env?)` — `dispatch spawn,<cmd>` (env vía
   `dispatch spawn_shell,VAR=x cmd`). LA MÁS VALIOSA: las apps heredan el
   entorno del compositor, lo que debería resolver el registro AT-SPI a
   medias de GTK lanzadas desde shell pelada. Verifica: aparece en
   `get all-clients` (con timeout, las GTK tardan segundos en mapear).
2. `close_window(window_id)` — `dispatch killclient client,<id>`.
   Verifica: el id desaparece de `all-clients`. Destructiva: documentar
   en mayúsculas; el agente decide, el MCP no pide confirmación.
3. `toggle_floating(window_id)` — `dispatch togglefloating client,<id>`.
   Precondición de toda geometría (en tiling, mover/resizear una tiled no
   hace nada). Verifica `is_floating` releído.
4. `minimize_window(window_id)` / `restore_minimized(window_id)` —
   `dispatch minimized` / `restore_minimized`. Verifica `is_minimized`.
5. `toggle_maximized(window_id)` — `dispatch togglemaximizescreen client,<id>`.
   Verifica `is_maximized`.

## P1 — geometría y layout (solo floating)

6. `move_window(id,x,y)` / `resize_window(id,w,h)` — `dispatch movewin,…` /
   `dispatch resizewin,…`. Verifica `x/y/w/h` releídos de `get client`.
   Si la ventana es tiled → error honesto `not_floating` sugiriendo
   `toggle_floating` (nunca implícito).
7. `center_window(id)` — `dispatch centerwin client,<id>`. Para diálogos.
8. `set_layout(name)` — `dispatch setlayout,<name>`. Layouts según compositor
   (T = tiling, ver `layout` en `get all-tags`).
9. `get_tags()` — expone `get all-tags` (layout, `client_count`,
   `is_urgent`, `is_active` por tag). Contexto barato para organizar.
10. `get_monitors()` — expone `get all-monitors` (geometría y escala del
    output). Habría evitado el fiasco del factor 2x en `click_at`.

## P2 — contexto de entrada y sesión

11. `get_keyboard_layout()` / `get_keymode()` — verificado vivo
    (`Spanish (Latin American)` / `default`). Lo que `wtype` escribe depende
    del layout; sin esto `send_keys` es a ciegas ante layouts no-US.
12. `focus_stack(direction)` — `dispatch focusstack,<next|prev>`.
    Navegar foco sin conocer ids.
13. `toggle_scratchpad()` — `dispatch toggle_scratchpad`. El agente puede
    tener su terminal/notas siempre a mano.

## Rechazadas (denylist)

- `quit`, `chvt`, `sleep_monitor`, `disable_monitor`: apagan o destruyen
  la sesión. Nunca exponer.
- Screenshots: prohibido por el pivote (AT-SPI o nada).
- Acciones compuestas tipo `run_sequence`: ocultan pasos al loop de Jev.
  Granularidad a propósito.

## P3 — investigación (no ahora)

- Streams `watch` (focusing-client, all-clients, tags…) → notificaciones
  MCP reactivas para agentes event-driven. Complejidad alta: el transporte
  Streamable HTTP actual es request/response.
