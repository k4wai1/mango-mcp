# source me desde la raíz del repo: . ./env.sh
# OJO: las líneas WLR_* son SOLO para builds/arranques headless. En una
# sesión MangoWC viva NO las sourcees (heredarían backends falsos a tus apps).
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/.local/lib:${LD_LIBRARY_PATH:-}"
export PKG_CONFIG_PATH="$HOME/.local/lib/pkgconfig:$HOME/.local/lib64/pkgconfig:$HOME/.local/share/pkgconfig:${PKG_CONFIG_PATH:-}"
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
export WLR_BACKENDS=headless
export WLR_HEADLESS_OUTPUTS=1
export WLR_LIBINPUT_NO_DEVICES=1
