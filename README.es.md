# mango-mcp

**Computer-use para Wayland: un servidor MCP ligero que permite a un agente de IA ver y controlar un escritorio MangoWC.**

[![Go](https://img.shields.io/badge/Go-1.24+-00ADD8?logo=go&logoColor=white)](https://go.dev)
[![C / wlroots](https://img.shields.io/badge/C-wlroots-283593?logo=c&logoColor=white)](https://gitlab.freedesktop.org/wlroots/wlroots)
[![MCP](https://img.shields.io/badge/MCP-Model%20Context%20Protocol-6E56CF)](https://modelcontextprotocol.io)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![E2E](https://github.com/k4wai1/mango-mcp/actions/workflows/e2e.yml/badge.svg)](https://github.com/k4wai1/mango-mcp/actions/workflows/e2e.yml)

[Read in English](README.md)

## Por qué existe

Wayland aísla a los clientes a propósito: no hay captura global de pantalla ni entrada sintética al estilo X11, y los portales junto con `ydotool`/`uinput` son frágiles, exigen permisos o van a ciegas. mango-mcp toma otro camino: un parche mínimo dentro del compositor MangoWC expone un socket Unix `0600` con exactamente las primitivas que necesita un agente (listar y enfocar ventanas, inyectar ratón y teclado, capturar un monitor o una ventana, enmascarar ventanas bloqueadas), mientras que el trabajo pesado —recorrido AT-SPI2, redimensionado y compresión de imágenes, portapapeles— vive en un servidor MCP en Go que se ejecuta bajo demanda. El resultado es rápido, ligero y auditable.

## Características clave

- **Bajo consumo** — el agente del compositor son ~2.0k líneas de C como fuentes reales en `agent/`; el servidor MCP sumó ~108 MiB de RSS en pruebas headless, y no se ejecuta nada si no se llama a una herramienta.
- **Capturas sin copias extra** — las capturas se transfieren mediante `memfd` con `SCM_RIGHTS` por el socket del agente, con respaldo a archivo PPM para kernels antiguos o limitados.
- **Seguridad dura en el compositor (`agent_locked`)** — la persona vincula `Super+Shift+L` para bloquear la ventana enfocada. Recibe un borde rojo, el agente obtiene `ERR_AGENT_LOCKED` y las capturas la pintan en negro (`srgb(0,0,0)`). El agente nunca puede desbloquearla.
- **Híbrido AT-SPI2 + visión multimodal** — lee etiquetas, roles y texto del árbol de accesibilidad y recurre a `capture_screen` cuando una app no expone nada. Sin el peso de OCR/Tesseract.
- **Coordenadas relativas a la ventana que funcionan** — `capture_screen` informa `origin_x/origin_y`, `original_w/h`, `captured_w/h` y `scale`; `mouse_*` acepta `window_id` más píxeles de la imagen y reescala automáticamente, incluso si la imagen se redujo.
- **Probado headless (sin GPU) y en escritorio real con XWayland.**

## Arquitectura

```mermaid
flowchart LR
    A["LLM / cliente MCP"] <-->|"stdio · JSON-RPC"| B["mcp-mango<br/>(Go)"]
    B <-->|"JSON-RPC NDJSON<br/>$XDG_RUNTIME_DIR/mango-agent.sock · 0600"| C["MangoWC + parche de agente<br/>(C / wlroots)"]
    C --> D["Clientes Wayland<br/>GTK · Qt · Chromium"]
    B -.->|"AT-SPI2 sobre D-Bus"| D
```

El parche en C solo despacha: valida la petición, inyecta entrada a través de wlroots y renderiza las capturas. Todo lo caro se queda en el proceso Go, así que el compositor mantiene su latencia y memoria normales.

## Inicio rápido

### 1. Parchear y compilar MangoWC

```sh
git clone https://github.com/mangowm/mango
git clone https://github.com/k4wai1/mango-mcp
cd mango
git checkout 0.19.22
../mango-mcp/scripts/apply-patch.sh .
meson setup build --buildtype=release
ninja -C build
sudo ninja -C build install
```

El agente vive como fuentes C reales en `agent/` más un parche mínimo de hooks
upstream en `patches/mango-hooks.patch`; `scripts/apply-patch.sh` copia el módulo
y aplica los hooks de forma idempotente. Si prefieres un único archivo, descarga
`mango-agent-control.patch` de la última release y usa `git apply`.

### 2. Configurar el atajo de bloqueo humano

Añade a `~/.config/mango/config.conf`:

```ini
bind=SUPER,Shift,l,toggle_agent_lock,
agentlockcolor=0xe01b24ff
# Ventanas que deben nacer bloqueadas para el agente (regex POSIX, sin distinguir mayúsculas):
# agentlockrule=app_id:org.keepassxc.KeePassXC
# agentlockrule=title:.*KeePass.*
```

Para soporte AT-SPI2 (opcional, recomendado):

```sh
gsettings set org.gnome.desktop.interface toolkit-accessibility true
```

Reinicia MangoWC para que tomen efecto el binario y la configuración nuevos. El socket aparece en `$XDG_RUNTIME_DIR/mango-agent.sock` con modo `0600`.

### 3. Compilar y registrar mcp-mango

```sh
cd mcp-mango
go build -o mcp-mango .
```

O instala un binario estático precompilado desde una release (`CGO_ENABLED=0`, linux amd64/arm64):

```sh
curl -fL -o mcp-mango https://github.com/k4wai1/mango-mcp/releases/latest/download/mcp-mango-linux-amd64
chmod +x mcp-mango
```

Los usuarios de Arch pueden ejecutar `makepkg -si` con el `PKGBUILD` incluido; las fuentes del agente, el parche de hooks y `apply-patch.sh` se instalan en `/usr/share/mcp-mango/`.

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

Clientes MCP genéricos:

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

## Entrada en segundo plano

`mouse_action` y `keyboard_action` aceptan `background: true` junto con `window_id`. En este modo el compositor entrega los eventos sintéticos de puntero o teclado directamente a la ventana objetivo: el cursor físico no se mueve, el foco visual (`focused_id`, bordes) se conserva y el foco de teclado se redirige solo durante la llamada para restaurarse después a la superficie anterior. Es best-effort: si el punto solicitado no se puede resolver a la superficie de la ventana (por ejemplo, está ocluida o en un tag inactivo), la llamada devuelve un error en lugar de robar la entrada de la persona.

```json
{ "action": "move", "window_id": 42, "x": 10, "y": 10, "background": true }
```

## Flujo de trabajo con tag de agente

Mantén las aplicaciones del agente en un tag dedicado para que nunca colisionen con las ventanas de la persona. Usa `workspace_action` con `switch_tag` para crear o cambiar a ese tag, y combínalo con `background: true` cuando el agente necesite escribir o hacer clic sin quitarle el foco a la persona. La persona puede seguir trabajando en otro tag mientras el agente controla sus propias aplicaciones en el tag de agente.

## Referencia de herramientas MCP

| Categoría | Herramienta | Qué hace |
|---|---|---|
| Ventana y espacio de trabajo | `desktop_state` | Monitores, tags activos, layout, cursor e id de la ventana enfocada. |
| | `list_windows` | Todas las ventanas con id, app_id, título, pid, tags, geometría y estado de bloqueo. |
| | `window_action` | focus, close, minimize, maximize, fullscreen, move, resize o move_to_tag. |
| | `workspace_action` | switch_tag, set_layout, exec, intercambiar ventanas o focus_monitor. |
| Visión | `capture_screen` | Captura de pantalla completa, región o ventana con metadatos de coordenadas; las ventanas bloqueadas se pintan en negro. |
| Accesibilidad / UI | `get_ui_tree` | Elementos AT-SPI2: rol, nombre, texto y bounds relativos a la ventana. |
| | `extract_text` | Texto visible de una ventana vía AT-SPI2. |
| | `click_element` | Clic en el centro de un elemento devuelto por `get_ui_tree`. |
| | `find_and_click_text` | Busca texto en el árbol AT-SPI2 y hace clic. |
| Ratón | `mouse_action` | Mueve, hace clic, arrastra o hace scroll con el puntero (coordenadas globales o relativas a la ventana). |
| Teclado | `keyboard_action` | Escribe texto UTF-8 arbitrario o envía combinaciones como `ctrl+c`, `alt+Tab` o `Return`. |
| Portapapeles | `clipboard` | Lee o escribe el portapapeles de Wayland como texto. |
| Seguridad y espera | `get_lock_status` | Lista las ventanas protegidas por el bloqueo humano. |
| | `wait_for` | Espera a una ventana, título/appid o texto AT-SPI2. |

## Modelo de seguridad (`agent_locked`)

`agent_locked` es un flag por ventana que controla la persona. Cuando está activo:

- el compositor rechaza toda acción del agente sobre esa ventana con `ERR_AGENT_LOCKED` (foco, mover, clic, teclas, portapapeles mientras tiene el foco y captura);
- la ventana se dibuja con `agentlockcolor` (rojo por defecto) para que la persona siempre la vea;
- `capture_screen` pinta la ventana en negro (`srgb(0,0,0)`), así sus píxeles nunca llegan al modelo.

El flag solo se alterna con el binding `toggle_agent_lock` dentro del compositor. No existe un método de desbloqueo en el socket del agente, así que un agente que se comporte mal no puede levantarlo. `agentlockrule` puede bloquear ventanas sensibles al nacer por app_id o título, además del atajo manual `Super+Shift+L`.

## Pruebas

```sh
cd mcp-mango
./test/e2e.sh
```

El test E2E arranca un MangoWC headless privado, abre dos ventanas `foot`, maneja el servidor MCP por stdio y verifica la ruta del bloqueo humano (`ERR_AGENT_LOCKED` más una captura negra). Requiere `foot` e ImageMagick `convert`. Define `MANGO_BIN=/ruta/al/mango/parcheado` si el binario no está en el árbol de compilación del repositorio.

### CI

GitHub Actions compila el compositor parcheado con Nix (fijado al upstream `0.19.22`, con el módulo del agente aplicado vía `scripts/apply-patch.sh`) y ejecuta el test E2E headless en cada push, pull request y ejecución manual. El workflow vive en [`.github/workflows/e2e.yml`](.github/workflows/e2e.yml); un job de Go separado ejecuta `go vet`, `go test`, `go build` y `scripts/check-hooks.sh`. Los runners alojados por GitHub no tienen un nodo DRM con EGL, así que el paso E2E se omite allí con un aviso; una ejecución manual fija `E2E_STRICT=1` y falla si el runner no puede ejecutarlo.

## Licencia

GNU GPL v3 o posterior — ver [LICENSE](LICENSE).
