Para no inflar la RAM de MangoWC (escrito en C sobre dwl, wlroots y scenefx), la arquitectura correcta es dividir el proyecto en dos piezas:
 * Parche mínimo en MangoWC (.patch en C): Solo añade un socket Unix ($XDG_RUNTIME_DIR/mango-agent.sock), una bandera agent_locked por ventana y comandos directos al compositor (geometría, gestión de ventanas, inyección de teclado/ratón y volcado de pantalla bajo demanda). En reposo consume apenas unos kilobytes extra.
 * Servidor MCP externo bajo demanda (Go o Node con pnpm): Se ejecuta solo cuando el LLM lo necesita. Traduce las llamadas MCP al socket de MangoWC y carga la lógica pesada únicamente cuando se invoca: extracción de árbol de accesibilidad (AT-SPI2 por D-Bus para botones y texto real), OCR como respaldo si una app no expone accesibilidad, y compresión/redimensionado de capturas para no saturar el contexto del LLM.
(En tu VPS sin GPU, MangoWC sí puede compilarse y probarse automáticamente ejecutándolo en modo headless con renderizado por software mediante Mesa llvmpipe: WLR_BACKENDS=headless WLR_RENDERER=gles2 LIBGL_ALWAYS_SOFTWARE=1 WLR_NO_HARDWARE_CURSORS=1).
Catálogo completo de herramientas MCP para el LLM
Estas son todas las capacidades que el servidor MCP debe exponer para darle a cualquier agente control total estilo computer-use:
| Categoría | Herramienta MCP | Qué hace y parámetros clave |
|---|---|---|
| Estado y Ventanas | desktop_state | Devuelve monitores, tags activos, layout actual, posición del cursor y ventana enfocada. |
|  | list_windows | Lista todas las ventanas: id, app_id, title, pid, tags, x,y,w,h, estados (floating, fullscreen, minimized, focused) y agent_locked. |
|  | window_action | focus, close, minimize, maximize, fullscreen, toggle_floating, move(x,y), resize(w,h), move_to_tag(tag) por window_id. |
|  | workspace_action | Cambiar de tag, cambiar layout (scroller, tile, monocle, etc.), reorganizar/intercambiar ventanas en el stack o lanzar una app (exec). |
| Visión e Imágenes | capture_screen | Captura pantalla completa, región (x,y,w,h) o solo un window_id. Permite max_width y formato (webp/jpeg) para ahorrar tokens. Enmascara en negro cualquier ventana con agent_locked. |
| Texto y UI (Botones) | get_ui_tree | Consulta AT-SPI2 para el window_id indicado y devuelve elementos interactivos (element_id, role: botón/input/link/tab, name, text, bounds, enabled). |
|  | extract_text | Extrae texto visible de una ventana o región: primero intenta AT-SPI2 (rápido y exacto) y usa OCR bajo demanda solo si el árbol viene vacío. |
|  | click_element | Hace clic directo en un element_id devuelto por get_ui_tree (calculando el centro de su bounding box relativo a la ventana). |
|  | find_and_click_text | Busca una cadena visible (vía AT-SPI2 u OCR) en una ventana y hace clic en ella. |
| Ratón | mouse_move | Mueve el cursor a (x, y) globales o relativos a un window_id. |
|  | mouse_click | Clic left/right/middle, simple, doble o triple, en (x, y) o posición actual. |
|  | mouse_drag | Arrastra desde (x1, y1) hasta (x2, y2) (útil para sliders, texto o mover paneles). |
|  | mouse_scroll | Scroll vertical/horizontal (dx, dy) en una coordenada o ventana. |
| Teclado y Portapapeles | type_text | Escribe texto UTF-8 completo (soportando tildes y ñ) en la ventana enfocada o en un window_id específico. |
|  | press_keys | Envía combinaciones o teclas especiales (Ctrl+c, Alt+Tab, Return, Escape, Super+1). |
|  | clipboard_get / clipboard_set | Lee o escribe texto en el portapapeles de Wayland (bloqueado si la ventana enfocada tiene agent_locked). |
| Seguridad y Flujo | get_lock_status | Consulta qué ventanas están protegidas por el usuario (el agente nunca puede desbloquearlas; solo el atajo físico del usuario puede). |
|  | wait_for | Espera hasta timeout_ms a que aparezca una ventana, cambie un título o aparezca un texto/elemento en UI. |
Prompt maestro listo para pasarle a OpenCode (/go)
Copia y pega este bloque directamente en OpenCode (dentro del directorio donde quieras clonar el proyecto):
/go

TAREA: Crear un parche limpio y aplicable para MangoWC (https://github.com/mangowm/mango) + un servidor MCP externo bajo demanda que permita a un LLM controlar todo el entorno Wayland (agent-use-compute), diseñado para mínimo consumo de RAM en el compositor y verificable en este VPS sin GPU.

RESTRICCIONES ESTRICTAS:
1. SIN GPU EN ESTE VPS: Compila con meson/ninja y ejecuta todas las pruebas de integración levantando MangoWC en modo headless con renderizado por software:
   WLR_BACKENDS=headless WLR_RENDERER=gles2 LIBGL_ALWAYS_SOFTWARE=1 WLR_NO_HARDWARE_CURSORS=1
2. CERO BLOAT EN MANGOWC: El código C dentro del compositor debe ser mínimo y no cargar librerías pesadas (ni OCR, ni D-Bus/AT-SPI, ni compresores de imagen complejos en memoria permanente). En reposo el overhead de RAM debe ser despreciable.
3. ENTREGABLE COMO PARCHE LIMPIO: Todos los cambios sobre mangowm/mango deben poder exportarse y aplicarse limpiamente con `git diff > mango-agent-control.patch` sobre el commit base, sin romper las funciones existentes ni la compilación normal.
4. SEGURIDAD DURA EN EL COMPOSITOR (AGENT LOCK):
   - Añade el campo `bool agent_locked` en la estructura de cliente/ventana de MangoWC.
   - Añade una acción configurable para atajo de teclado en el config de MangoWC: `toggle_agent_lock` (con indicador visual opcional, ej. borde rojo/distinto en la ventana bloqueada).
   - Cuando una ventana tenga `agent_locked == true`:
     * El compositor DEBE rechazar con error `ERR_AGENT_LOCKED` cualquier intento del socket de enfocarla, moverla, redimensionarla, cerrarla, inyectar teclado/ratón sobre ella o capturarla individualmente.
     * En capturas de pantalla completa o de región, el rectángulo ocupado por cualquier ventana `agent_locked` DEBE pintarse en negro antes de entregar la imagen.
     * El socket IPC NUNCA debe exponer un comando para desactivar `agent_locked` (solo el usuario humano mediante su atajo puede hacerlo).

ARQUITECTURA A IMPLEMENTAR:

PARTE 1: Parche en MangoWC (`mango-agent-control.patch`)
- Añadir un servidor IPC ligero sobre Unix Domain Socket (`$XDG_RUNTIME_DIR/mango-agent.sock`, permisos 0600) integrado en el event loop de Wayland (`wl_event_loop_add_fd`), usando protocolo JSON-RPC línea por línea (NDJSON).
- Comandos obligatorios en el socket C:
  1. `ping` / `get_state`: monitores, tags activos, layout, cursor (x,y), id de ventana enfocada.
  2. `list_windows`: id único, app_id, title, pid, tagmask, monitor, geometría (x,y,w,h), estados (floating, fullscreen, minimized, focused, agent_locked).
  3. `window_action`: focus, close, minimize, maximize, fullscreen, toggle_floating, move(x,y), resize(w,h), move_to_tag(tag).
  4. `workspace_action`: switch_tag, set_layout, swap/reorder, exec(cmd).
  5. `input_mouse`: move(abs/rel/window_id), button(left/right/middle, press/release/click/double), drag, scroll. Inyectado directamente vía wlr_seat / virtual pointer para que funcione en cualquier cliente Wayland y XWayland.
  6. `input_keyboard`: type_text (UTF-8 completo) y key_combo (modificadores + keysym, press/release/tap) vía virtual keyboard / seat.
  7. `capture`: captura bajo demanda (full, region x,y,w,h, o window_id) escribiendo buffer raw/PNG a un archivo temporal o shm y liberando toda la memoria inmediatamente tras responder. Aplicar máscara negra sobre ventanas `agent_locked`.

PARTE 2: Servidor MCP externo (`mcp-mango/`)
- Escríbelo en Go (binario único y mínimo consumo de RAM) implementando Model Context Protocol sobre stdio (y opcionalmente SSE/HTTP local).
- Toda la lógica pesada se ejecuta bajo demanda solo al invocarse la herramienta:
  1. Árbol de accesibilidad (`get_ui_tree`, `click_element`): consultar AT-SPI2 vía D-Bus filtrando por PID/título obtenido de MangoWC para listar botones, inputs, links, pestañas y sus coordenadas exactas.
  2. Extracción de texto (`extract_text`, `find_and_click_text`): usar AT-SPI2 primero; solo si devuelve vacío, invocar OCR externo (`tesseract` vía subproceso) sobre la captura recortada.
  3. Procesamiento de imágenes (`capture_screen`): redimensionar (`max_width`) y comprimir a WebP/JPEG para minimizar tokens al LLM, limpiando archivos temporales al terminar.
  4. Portapapeles (`clipboard_get`, `clipboard_set`): vía `wl-clipboard` o protocolo nativo, respetando si la ventana enfocada está en `agent_locked`.
  5. Utilidades (`wait_for`, `get_lock_status`).
- Exponer TODAS estas herramientas MCP con esquemas JSON claros y descripciones pensadas para que un LLM sepa usarlas sin ambigüedad:
  `desktop_state`, `list_windows`, `window_action`, `workspace_action`, `capture_screen`, `get_ui_tree`, `extract_text`, `click_element`, `find_and_click_text`, `mouse_move`, `mouse_click`, `mouse_drag`, `mouse_scroll`, `type_text`, `press_keys`, `clipboard_get`, `clipboard_set`, `get_lock_status`, `wait_for`.

PLAN DE VERIFICACIÓN OBLIGATORIO ANTES DE TERMINAR:
1. Clonar `mangowm/mango`, revisar dependencias del sistema y compilarlo limpio primero.
2. Implementar el parche en C y verificar que `git diff > mango-agent-control.patch` aplica limpiamente en un checkout fresco.
3. Escribir y ejecutar un test end-to-end headless en este VPS:
   - Levantar MangoWC parcheado en headless (software rendering).
   - Abrir 2 ventanas simples de prueba (ej. terminales o apps GTK/Wayland ligeras).
   - Probar vía el servidor MCP: `list_windows`, mover/reorganizar ventanas, `type_text`, `mouse_click`, `capture_screen`.
   - Activar `agent_locked` en una ventana y verificar que: (a) las acciones sobre ella devuelven `ERR_AGENT_LOCKED`, y (b) su área sale en negro en `capture_screen`.
   - Medir RSS de MangoWC antes y después para confirmar bajo impacto en RAM.
4. Dejar un `README.md` con instrucciones de aplicación del parche, configuración del atajo `toggle_agent_lock` en MangoWC y cómo registrar `mcp-mango` en OpenCode / clientes MCP.
