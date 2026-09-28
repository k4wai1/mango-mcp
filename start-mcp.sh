#!/usr/bin/env bash
# Arranque del servidor MCP. Uso: ./start-mcp.sh [PORT] (desde la raíz del repo)
# Lee OPENROUTER_API_KEY de ./.env (dotenvy). Requiere MANGO_INSTANCE_SIGNATURE
# en el entorno (lo exporta el compositor en sesiones vivas).
set -euo pipefail
PORT="${1:-${PORT:-51234}}"
export PORT
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:/usr/bin:/bin"
export LD_LIBRARY_PATH="$HOME/.local/lib:${LD_LIBRARY_PATH:-}"
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
mkdir -p "$XDG_RUNTIME_DIR"
cd "$(dirname "$0")"
exec ./mango-mcp-server/target/release/mango-mcp-server >> logs/mcp-"$PORT".log 2>&1
