#!/usr/bin/env bash
# mango-mcp setup.sh — idempotente, Debian 12/13. Compila MangoWC + deps desde src/.
# Solo necesario si el sistema NO trae MangoWC/wlroots/scenefx compatibles.
# Uso:
#   ./setup.sh user        -> todo lo que NO necesita root (rust, clones, builds en $HOME/.local)
#   sudo ./setup.sh root   -> solo apt deps
set -euo pipefail
MODE="${1:-user}"
PREFIX="${PREFIX:-$HOME/.local}"
SRC="$HOME/mango-mcp/src"
LOGS="$HOME/mango-mcp/logs"
JOBS="${JOBS:-1}"  # máquinas pequeñas: -j1 para no hacer OOM

log(){ echo "[setup:$MODE] $*"; }

apt_root() {
  log "instalando dependencias del sistema (requiere sudo)..."
  apt update
  apt install -y \
    build-essential meson ninja-build pkg-config git curl ca-certificates bison xkb-data \
    libwayland-dev wayland-protocols libinput-dev libdrm-dev \
    libxkbcommon-dev libpixman-1-dev \
    libliftoff-dev libseat-dev seatd libpcre2-dev hwdata libpciaccess-dev \
    libxml2-dev libffi-dev libexpat1-dev \
    xwayland libxcb1-dev libxcb-composite0-dev libxcb-icccm4-dev \
    libxcb-render0-dev libxcb-res0-dev libxcb-randr0-dev \
    libavutil-dev libavcodec-dev libavformat-dev \
    libgbm-dev libegl-dev libgles-dev libgl-dev libcjson-dev libpango1.0-dev
  # NOTA: libdisplay-info-dev no existe en bookworm (solo trixie/backports):
  # se compila desde fuente en setup.sh user (paso previo a wlroots).
  log "core OK. Terminales de prueba (opcional, sin fallar si no existen):"
  apt install -y foot || true
  log "apt OK."
}

ensure_rust() {
  if command -v cargo >/dev/null 2>&1; then log "cargo ya instalado: $(cargo --version)"; return; fi
  log "instalando rustup (usuario, sin sudo)..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o /tmp/rustup.sh
  sh /tmp/rustup.sh -y --profile minimal --default-toolchain stable
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env" || true
  log "rust OK: $(cargo --version)"
}

git_sync() { # $1 url $2 dir $3 branch/tag opcional
  local url="$1" dir="$2" ref="${3:-}"
  if [ -d "$dir/.git" ]; then log "update $dir"; git -C "$dir" fetch --depth 1 origin tag "${ref}" 2>/dev/null || git -C "$dir" fetch --depth 1 origin ${ref:-} 2>/dev/null || git -C "$dir" fetch || true
    if [ -n "$ref" ]; then git -C "$dir" checkout -q "$ref" || git -C "$dir" checkout -q FETCH_HEAD || true; fi
  else log "clone $url -> $dir"; git clone --depth 1 ${ref:+-b "$ref"} "$url" "$dir"
  fi
}

meson_build() { # $1 srcdir [$2... extra opts]
  local src="$1"; shift
  log "build $src"
  rm -rf "$src/build"
  local noex=""
  if grep -q "examples" "$src/meson_options.txt" 2>/dev/null; then noex="-Dexamples=false"; fi
  meson setup "$src/build" "$src" --prefix="$PREFIX" --libdir=lib --buildtype=release $noex "$@" 2>&1 | tee "$LOGS/$(basename "$src").meson.log"
  ninja -C "$src/build" -j"$JOBS" 2>&1 | tee "$LOGS/$(basename "$src").ninja.log"
  ninja -C "$src/build" install 2>&1 | tee -a "$LOGS/$(basename "$src").ninja.log"
  ldconfig -n "$PREFIX/lib" 2>/dev/null || true; ldconfig -n "$PREFIX/lib64" 2>/dev/null || true
}

user_all() {
  mkdir -p "$SRC" "$LOGS" "$PREFIX"
  export PATH="$PREFIX/bin:$HOME/.cargo/bin:$PATH"
  export PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig:$PREFIX/lib64/pkgconfig:$PREFIX/share/pkgconfig:${PKG_CONFIG_PATH:-}"
  export LD_LIBRARY_PATH="$PREFIX/lib:$PREFIX/lib64:${LD_LIBRARY_PATH:-}"
  ensure_rust
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env" 2>/dev/null || true
  if ! command -v meson >/dev/null 2>&1; then
    log "meson no encontrado: intenta pip --user..."
    python3 -m pip install --user -U --break-system-packages meson ninja 2>&1 | tail -n 2 || true
    export PATH="$HOME/.local/bin:$PATH"
  else
    mv_ver="$(meson --version 2>/dev/null || echo 0)"
    log "meson sistema: $mv_ver (wlroots exige >=1.3)"
    if [ "$(printf '1.3\n%s\n' "$mv_ver" | sort -V | head -n1)" != "1.3" ]; then
      log "meson <1.3: actualizo con pip --user..."
      python3 -m pip install --user -U --break-system-packages meson ninja 2>&1 | tail -n 2 || true
      export PATH="$HOME/.local/bin:$PATH"
      hash -r 2>/dev/null || true
      log "meson ahora: $(meson --version 2>/dev/null || echo ?) en $(command -v meson)"
    fi
  fi
  git_sync https://gitlab.freedesktop.org/wayland/wayland.git "$SRC/wayland" "1.26.0"
  git_sync https://gitlab.freedesktop.org/mesa/drm.git "$SRC/drm" "libdrm-2.4.134"
  git_sync https://gitlab.freedesktop.org/libinput/libinput.git "$SRC/libinput" "1.31.3"
  git_sync https://gitlab.freedesktop.org/wayland/wayland-protocols.git "$SRC/wayland-protocols" "1.49"
  git_sync https://gitlab.freedesktop.org/pixman/pixman.git "$SRC/pixman" "pixman-0.46.4"
  git_sync https://github.com/xkbcommon/libxkbcommon.git "$SRC/xkbcommon" "xkbcommon-1.12.4"
  git_sync https://gitlab.freedesktop.org/emersion/libdisplay-info.git "$SRC/libdisplay-info" ""
  git_sync https://gitlab.freedesktop.org/wlroots/wlroots.git "$SRC/wlroots" "0.20.2"
  git_sync https://github.com/wlrfx/scenefx.git "$SRC/scenefx" "0.5"
  git_sync https://github.com/DreamMaoMao/mangowc.git "$SRC/mangowc" ""
  # Si mangowc trae submódulo mmsg separado, también:
  git_sync https://github.com/DreamMaoMao/mmsg.git "$SRC/mmsg" "" || true

  # wayland-server >=1.26 exigido: scanner nuevo para validar wayland-protocols 1.49 (bookworm trae 1.21)
  if [ "$(printf '1.26.0\n%s\n' "$(pkg-config --modversion wayland-server 2>/dev/null || echo 0)" | sort -V | head -n1)" != "1.26.0" ]; then
    meson_build "$SRC/wayland" -Ddocumentation=false
  else
    log "wayland-server >=1.26 ya disponible, salto build"
  fi
  # libdrm >=2.4.129 exigido por wlroots (bookworm trae 2.4.114)
  if [ "$(printf '2.4.129\n%s\n' "$(pkg-config --modversion libdrm 2>/dev/null || echo 0)" | sort -V | head -n1)" != "2.4.129" ]; then
    meson_build "$SRC/drm" -Dman-pages=disabled
  else
    log "libdrm >=2.4.129 ya disponible, salto build"
  fi
  # libinput >=1.27.1 exigido por mangowc (bookworm trae 1.22.1)
  if [ "$(printf '1.27.1\n%s\n' "$(pkg-config --modversion libinput 2>/dev/null || echo 0)" | sort -V | head -n1)" != "1.27.1" ]; then
    meson_build "$SRC/libinput" -Dtests=false -Ddocumentation=false -Ddebug-gui=false
  else
    log "libinput >=1.27.1 ya disponible, salto build"
  fi
  # wayland-protocols >=1.47 exigido por wlroots (bookworm trae 1.31; es solo XML, rápido)
  if [ "$(printf '1.47\n%s\n' "$(pkg-config --modversion wayland-protocols 2>/dev/null || echo 0)" | sort -V | head -n1)" != "1.47" ]; then
    meson_build "$SRC/wayland-protocols" -Dtests=false
  else
    log "wayland-protocols >=1.47 ya disponible, salto build"
  fi
  # pixman >=0.43.0 exigido por wlroots (bookworm trae 0.42.2)
  if [ "$(printf '0.43.0\n%s\n' "$(pkg-config --modversion pixman-1 2>/dev/null || echo 0)" | sort -V | head -n1)" != "0.43.0" ]; then
    meson_build "$SRC/pixman"
  else
    log "pixman >=0.43.0 ya disponible, salto build"
  fi
  # xkbcommon >=1.8.0 exigido por wlroots (bookworm trae 1.5.0)
  if [ "$(printf '1.8.0\n%s\n' "$(pkg-config --modversion xkbcommon 2>/dev/null || echo 0)" | sort -V | head -n1)" != "1.8.0" ]; then
    meson_build "$SRC/xkbcommon" -Denable-docs=false -Denable-x11=false -Denable-bash-completion=false
  else
    log "xkbcommon >=1.8.0 ya disponible, salto build"
  fi
  # libdisplay-info no existe en bookworm: compilar primero (pequeña, sin deps raras)
  if pkg-config --exists display-info 2>/dev/null || [ -f "$PREFIX/lib/pkgconfig/display-info.pc" ]; then
    log "display-info ya instalado, salto build"
  else
    meson_build "$SRC/libdisplay-info"
  fi
  if [ -f "$PREFIX/lib/pkgconfig/wlroots-0.20.pc" ] || [ -f "$PREFIX/share/pkgconfig/wlroots-0.20.pc" ] || [ -f /usr/lib/x86_64-linux-gnu/pkgconfig/wlroots-0.20.pc ] \
    ; then log "wlroots ya instalado, salto build"; else meson_build "$SRC/wlroots"; fi
  if [ -f "$PREFIX/lib/pkgconfig/scenefx-0.5.pc" ] || [ -f /usr/lib/x86_64-linux-gnu/pkgconfig/scenefx-0.5.pc ] \
    ; then log "scenefx ya instalado, salto build"; else meson_build "$SRC/scenefx"; fi
  log "build mangowc (sin xwayland: wlroots se compiló sin X; ver AGENTS.md para reactivarlo)..."
  meson_build "$SRC/mangowc" -Dxwayland=disabled
  if [ -d "$SRC/mmsg" ] && [ -f "$SRC/mmsg/meson.build" ]; then meson_build "$SRC/mmsg"; fi
  log "binarios:"
  ls -lh "$PREFIX/bin/mango" "$PREFIX/bin/mmsg" "$SRC/mangowc/build/mango" "$SRC/mangowc/build/mmsg" 2>&1 || true
  which mango mmsg 2>&1 || true
  log "USER DONE. Siguiente: export PATH=\$HOME/.local/bin:\$PATH y 'mmsg --help'"
}

case "$MODE" in
  root) apt_root ;;
  user) user_all ;;
  *) echo "uso: $0 [root|user]"; exit 1 ;;
esac
