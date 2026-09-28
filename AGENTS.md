# AGENTS.md — mango-mcp

## Filosofía de lectura de GUI (pivote 2026-09-27, vinculante)

- **AT-SPI es la única fuente de lectura de contenido de ventanas.**
  Vía D-Bus (`org.a11y.Bus`), con el crate Rust `atspi` (zbus, nativo).
- **No hay OCR, no hay screenshots, no hay análisis de imagen.**
  Ni tesseract, ni grim, ni imagemagick, ni canvas. Verificado: cero
  referencias en `mango-mcp-server/` (las menciones en `src/*` son de
  los upstreams vendored, no de este proyecto).
- **Si AT-SPI no expone una ventana, el MCP lo reporta como
  `window_not_accessible` y no intenta alternativas.** Respuesta con
  `accessible:false + reason + can_continue:false`. El agente decide si
  cambia de estrategia; el MCP no adivina.
- Justificación: Wayland no permite leer contenido de otras ventanas a
  nivel de protocolo, y OCR introduce falsos positivos que rompen la
  fiabilidad del agente.
- **Jev decide, no ejecuta.** Interpreta estados, elige acciones, verifica
  resultados, declara imposibilidad. No lee texto de GUI (lo hace el MCP
  vía AT-SPI) ni mueve el ratón (lo hace el MCP vía AT-SPI/wtype/ydotool).
- **Entrada**: `wtype` (teclado Wayland) primero; `ydotool` (requiere
  `ydotoold` como root) como fallback de teclado y única vía de ratón.
  Orden de preferencia para actuar: `invoke_accessible_action` (AT-SPI,
  sin coordenadas) > `send_keys` (wtype) > `click_at` (ydotool, último
  recurso, documentar por qué en cada uso).

## Flujo verificado: Brave a tag 3 en fullscreen (2026-09-27)

Flujo típico de agente, ejecutado entero por MCP (`logs/brave-tag3-fullscreen.json`):
`list_windows` → Brave id 2 → `focus_window(2)` → `move_to_tag(2,3)`
→ `switch_tag(3)` → `set_fullscreen(2,true)`. Todo `verified:true` salvo
el foco entre tags (quirk 0.14.4: `focusid` no conmuta; `focus_window`
ahora devuelve `verified` explícito en vez de `ok` a ciegas).
- `move_to_tag(id, n)`: `dispatch tag,<n> client,<id>` (n = índice 1..9,
  mmsg lo pasa a máscara). Verifica con `tags` de `get client`.
- `switch_tag(n)`: `dispatch view,<n>`. Verifica con `active_tags`.
- `set_fullscreen(id, bool)`: idempotente (lee `is_fullscreen`, solo hace
  `togglefullscreen` si hace falta). Verifica releyendo.
- Sintaxis vieja (`mmsg -s -c/-t/-d`) descartada: en 0.14.4 devuelve
  `{"error":"unknown command"}` con exit 0. Solo sintaxis nueva.

## Flujo canónico end-to-end (el agente lo sigue al pie de la letra)

```
1. get_desktop_state_full()       → ventanas disponibles (herramienta existente get_desktop_state)
2. focus_window(id)               → enfocar la app objetivo
3. get_accessible_tree_summary(id) → ¿es accesible?
   ├─ NO (accessible:false) → devolver window_not_accessible. FIN. Sin alternativas.
   └─ SÍ → continuar
4. ask_jev_plan(goal, summary, available_actions) → próxima acción + done?
5. Para cada paso (hasta max_steps):
   a. ask_jev_choose_element(goal_step, summary) → nombre de elemento + confianza
   b. invoke_accessible_action(id, [nombre], acción) → ejecutar (sin coordenadas)
      └─ si la acción no existe → send_keys documentando por qué (último recurso: click_at)
   c. esperar 200ms
   d. get_accessible_tree_summary(id) → estado nuevo
6. ask_jev_verify(goal, estado_final, expected)
7. Devolver resultado + evidencia (árbol final, acciones ejecutadas)
```

Si en cualquier paso `accessible:false`, el agente para y reporta.
No hay camino alternativo. El MCP no inventa contenido.

## Entrada y ydotool (verificado 2026-09-27)

- `ydotoold` corre como **servicio de sistema** (no manual):
  `/etc/systemd/system/ydotoold.service` con
  `ExecStart=/usr/bin/ydotoold -p /run/user/1000/.ydotool_socket -o 1000:1000`
  (enabled + active). Requiere `uinput` (`modprobe uinput` +
  `/etc/modules-load.d/uinput.conf` + usuario en grupo `input`).
- Socket en `/run/user/1000/.ydotool_socket` (modo 600, dueño luis).
  El MCP corre como luis: OK sin `YDOTOOL_SOCKET` extra.
  Verificado: `ydotool type "test"` escribe en la ventana con foco.
- Orden verificado en código: `invoke_accessible_action` = vía primaria
  (D-Bus AT-SPI puro, `ActionProxy::do_action`, cero ydotool — probado:
  `press` sobre botón `New Tab` de Brave → `result:true`, pestaña nueva
  visible en el árbol). `send_keys` (wtype→ydotool) solo con motivo
  documentado. `click_at` (ydotool, `0xC0/0xC1/0xC2`) último recurso.
- `send_keys` enfoca primero la ventana (`focus_window_raw`) + 200ms.

## Resultados de verificación (2026-09-27, noche)

- **Lector AT-SPI**: `get_window_content` en Brave → árbol real
  (frame+paneles+botones, `skipped:0`, geometría+acciones+estados).
  `get_accessible_tree_summary` en Brave → **297 elementos interactivos**.
- **`invoke_accessible_action` (vía primaria)**:
  `press` sobre `["New Tab"]` (DFS, sin coordenadas) → `result:true`,
  pestaña nueva comprobada en el árbol. **Cero ydotool en ese camino.**
- **Flujo Jev autónomo en Brave** (`logs/calc-jev/brave-newtab-flow.json`):
  plan `next_action=invoke_accessible_action` (0.99, done noul 0.05) →
  choose `New Tab` (confianza 1.0 entre 297) → invoke `result:true` →
  verify `goal_met` noul 0.83.
- **`send_keys` (wtype)**: `echo hola-mcp` en foot propio (ok, backend wtype);
  `2+3=` en gnome-calculator → **display muestra `5` (confirmación visual
  humana)**. La lectura del display por AT-SPI es imposible ahí (0 hojas):
  veredicto honesto `accessible:true` estructural pero sin elementos.
- **`click_at` (ydotool)**: mecanismo verificado (mousemove+click ejecutados
  sin error contra `ydotoold` vivo); atribución del efecto no concluyente
  por navegación concurrente del usuario. Códigos `0xC0/0xC1/0xC2`.
- **kcalc: NO apta como objetivo automatizado.** Rica (69 botones `Press`)
  pero las instancias desaparecen a los pocos minutos. Mezcla de causas:
  varias muertes fueron mis propios `pkill` de higiene (confirmado al menos
  un caso: `pkill -f "kcalc$"` mata también al objetivo) y otras (instancia
  de <10s de vida) sin explicación — strace solo capturó `exit(0)` de hilos
  workers, sin señal ni culpable en journal, y el propio strace murió por
  otro `pkill` antes del veredicto. Además kcalc es single-instance.
  No bloquear el proyecto por esto: la prueba 2+3=5 se hizo en
  gnome-calculator por teclado + confirmación humana.

## Tabla de accesibilidad por app (2026-09-27, MangoWC 0.14.4)

| App | Estado | Notas |
|---|---|---|
| Brave (`brave-browser`) | Rica y estable | frame+paneles+botones (`click`/`press`/`doDefault`), `skipped:0` |
| kcalc (`org.kde.kcalc`) | Rica (69 botones `Press`: Two/Add/Equals…) pero **ciclo de vida inestable** (muere en minutos, en investigación) | Requiere `QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1` |
| gnome-calculator | Solo contenedores (paneles/groupings, 0 hojas) | Ni con foco expone botones/display |
| zenity | No se registra en el bus | Si se lanza desde shell pelada |
| pcmanfm-qt, kitty | Fuera del bus | Sin a11y (Qt sin flag / terminal) |
| foot, Alacritty | Sin probar a fondo | — |

- Lanzar apps para test: `mmsg dispatch spawn,kcalc` (hereda entorno del
  compositor) o shell con `QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1`.
  Cerrar: `mmsg dispatch killclient client,<id>`.
- Lanzadas desde shell pelada, las GTK no se registran bien en AT-SPI
  (gnome-calculator parcial, zenity nada). Causa probable: les falta entorno
  de sesión que el compositor sí tiene. No pelear: usar Qt/Chromium o que el
  humano las lance.

## Trampas del crate `atspi` 0.30 / atspi-connection 0.14 (verificadas)

- **`AccessibilityConnection::object_as_accessible` tiene un bug en el
  fallback**: construye el `AccessibleProxy` SIN `destination` → todas las
  llamadas fallan en silencio (árbol `{"role":"unknown"}`, `skipped:0`).
  `atspi_reader.rs` construye todos los proxies a mano con
  `destination(bus).path(path)` explícitos. No volver a `object_as_accessible`.
- Correlación ventana→app por **PID** (`GetConnectionUnixProcessID` sobre el
  bus a11y), fallback por nombre. `busctl list` es una foto fija: las apps
  efímeras (kcalc) aparecen y desaparecen (`:1.37` se vio en vivo). No fiarse
  de una sola captura.
- `find_element`: cada segmento casa con `name` o `role` (insensible a
  mayúsculas) con **descenso DFS** — no hacen falta paths completos entre
  contenedores sin nombre (ej `["New Tab"]` vale).
- Cada `AccessibilityConnection::new()` abre una conexión al bus que no se
  cierra sola (se vieron `:1.18/:1.19/:1.30/:1.34` del mismo proceso).
  Pendiente: reutilizar una conexión compartida.

## Decisiones
- **Sintaxis mmsg canónica = nueva** (`get all-clients`, `get focusing-client`, `dispatch focusid,<id>`, `watch focusing-client`). La vieja (`-g -c`, `-d`) solo como fallback. El repo standalone `DreamMaoMao/mmsg` está deprecado (integrado en `mangowc/mmsg/`).
- **Versiones fijadas por `mangowc 0.17.3`**: `wlroots 0.20.2` + `scenefx 0.5` (el prompt pedía 0.19.2/0.4.1, obsoleto).
- **rmcp 3.4.1**: `RoleServer` se importa de `rmcp::{RoleServer}`, `Parameters` de `handler::server::wrapper::Parameters`, `schemars = "1"`, `get_info() -> ServerConfig` vía `ServerConfig::new(...)` (struct non-exhaustive, sin literal). Transporte `StreamableHttpService` stateless (`with_legacy_session_mode(false).with_json_response(true)`) en `/mcp` + `GET /sse` debug + `/health`.
- **Jev**: `POST /api/alpha/decisions`, `model typesafe/jev-1.13`, `{state, questions}`. Sin `OPENROUTER_API_KEY` → stub `{mock:true}` para probar sin gastar.
- **Estado**: `DesktopState{windows, focused_id, history(100)}` en `Arc<RwLock>`, actualizado en cada tool + task `watch focusing-client`.
- **Máquinas pequeñas**: todo con `CARGO_BUILD_JOBS=1` / `ninja -j1`, prefix `$HOME/.local`, logs en `logs/`.

## Dónde está cada cosa
- `setup.sh`: `root` = apt (lo ejecuta el humano con sudo), `user` = rust+clones+meson builds.
- `mango-mcp-server/src/`: `main.rs` (axum + puerto derivado), `tools.rs` (6 tools), `mangowc_ipc.rs` (dual sintaxis), `jev_client.rs`, `state.rs`.
- Nunca commitear `.env`. `focus = dispatch focusid,<id>` (`focus_by_id` en `parse_config.c`).

## Comandos que debes recordar
- `mmsg get all-clients | get focusing-client | get client <id> | dispatch focusid,<id> | watch focusing-client` (requiere `MANGO_INSTANCE_SIGNATURE`).
- JSON cliente: `{id, pid, foreign_toplevel_id, title, appid, monitor, tags, is_xwayland}`.

## Local (laptop Debian 13, 2026-09-27)

- **Quedarse en MangoWC 0.14.4** (`/usr/local/bin`, wlroots 0.19 + scenefx 0.4).
  No recompilar wlroots/scenefx ni tocar Mesa 25.0.7 del sistema.
  Fuentes vendored en `src/` (wlroots, scenefx, mangowc, mmsg y deps) solo
  como referencia; no recompilar si el sistema ya trae MangoWC compatible.
- **`get all-clients` en 0.14.4 devuelve `{"clients":[...]}`**, no array pelado
  como en 0.17.3. `parse_clients` soporta ambos. Además `mmsg` sale con
  exit 0 aunque el body sea `{"error":"unknown command"}` (flags viejos en
  binario nuevo): `list_windows_raw` lo rechaza explícitamente.
- `snapshot`: `secs_since_focus = -1.0` si `last_focus_ms == 0`.
- Operativa: `PORT` explícito al arrancar (si no, puerto derivado).
  `MANGO_INSTANCE_SIGNATURE` ya lo exporta el compositor
  (`/run/user/1000/mango-*.sock`). `pkill -f mango-mcp-server` se suicida
  (coincide con su propia cmdline): matar por PID o `pkill -x`.
- `dispatch focusid,<id>` verificado intra-tag; entre tags en 0.14.4 a veces
  devuelve `{"success":true}` sin conmutar. No pelear con el compositor.
- `.env` (chmod 600) con `OPENROUTER_API_KEY` real, en `.gitignore`.
  Jev real verificado: `choice foot 0.93 / noul 0.06`,
  `typesafe/jev-1.13-20260917`, ~$0.00005/llamada.

## Techo real y cabos sueltos (2026-09-27)

Lo que vale de este resultado:
- Brave con 297 elementos + `press` en `New Tab` por D-Bus puro = la prueba
  dura de que la accesibilidad pura funciona en apps complejas.
- El ciclo Jev completo (plan 0.99 → choose 1.0 entre 297 → invoke true →
  verify 0.83) es un agente eligiendo, actuando y verificando. Eso es lo
  difícil, y está hecho.
- El veredicto honesto sobre 2+3=5 ("el teclado escribió, el humano vio
  el 5; el MCP no puede verificarlo solo") es una limitación real, no un
  fracaso. Documentarla así es lo que prometía el pivote.
- El bug de `object_as_accessible` (ver arriba) merecería un issue upstream:
  cualquier proyecto que confíe en ese fallback está roto sin saberlo.
- kcalc descartada con evidencia > kcalc funcionando a medias.

Techo por diseño (no es bug del MCP, es AT-SPI en Linux en 2026):
automatizables = Blink/Gecko, GTK4 con bridge, Qt con
`QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1`. Fuera por diseño: terminales,
Electron sin flag, Flatpak/Snap, canvas/PDF/WebGL, y gnome-calculator
(estructural pero sin hojas: el caso más frustrante).

Cabos sueltos (deuda nombrada):
1. **`click_at` verificado a efecto (2026-09-27, noche).** Cerrado con el
   criterio previsto: botón `New Tab` por coordenadas → pestaña nueva
   (nodos `New Tab` 2→3 en el árbol). Hallazgos del camino, todos en código:
   `mousemove` sin `-a` es RELATIVO; ydotool habla en píxeles de dispositivo
   (aquí factor 2x) → `click_at` autocalibra (mover→leer `cursorpos`→reintentar
   1 vez; si no converge, falla honesto sin click a ciego; `MCP_YDOTOOL_SCALE`
   lo salta); códigos 1.0.4: left=`0xC0`, right=`0xC1`, middle=`0xC2`
   (middle/right estaban cruzados); y la respuesta trae `calibration` +
   `effect` (foco, ventanas ±, diff de summary) + `verified`.
   Trampa de tiling: si la ventana está en otro tag, el click cae sobre otro
   contenido — la verificación lo detecta (`verified:false`), no hay falsos
   positivos.
2. **Conexiones AT-SPI sin reutilizar.** Cada tool abre una conexión al bus
   (`:1.18/:1.19/:1.30/:1.34` vistas del mismo proceso). En sesiones largas
   de agente es un leak. Criterio de cierre: una `AccessibilityConnection`
   compartida (p. ej. en el estado o `OnceLock`) + `busctl list` estable.
3. **Umbral de `ask_jev_verify` sin definir.** El flujo Brave dio noul 0.83,
   no 1.0. Política propuesta (pendiente confirmar): si noul < 0.8,
   reintentar UNA vez con estado fresco; si sigue bajo, parar y reportar
   al humano con el estado final. Nunca loopear sin tope (`max_steps` manda).

## Nota histórica: headless sin GPU (2026-09-27)

- El proyecto nació contra una máquina sin render node (swrast sin
  `EGL_EXT_image_dma_buf_import` → `fx_renderer` no inicia). Todo lo
  verificado es contra compositor vivo; headless queda sin verificar.
- Si recompilas mangowc desde `src/` sin X en wlroots, usa
  `-Dxwayland=disabled` (reactivar: `libxcb-xkb-dev` + quitar el flag).
- MCP verificado sin compositor en su día: initialize, tools/list,
  get_desktop_state vacío, ask_jev mock, list_windows con error controlado.
