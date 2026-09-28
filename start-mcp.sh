#!/usr/bin/env bash
# Arranque del servidor MCP. Uso: ~/mango-mcp/start-mcp.sh [PORT]
# Lee OPENROUTER_API_KEY de ~/mango-mcp/.env (dotenvy, CWD=~/mango-mcp).
set -euo pipefail
PORT="${1:-${PORT:-51234}}"
export PORT
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:/usr/bin:/bin"
export LD_LIBRARY_PATH="$HOME/.local/lib:${LD_LIBRARY_PATH:-}"
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
mkdir -p "$XDG_RUNTIME_DIR"
cd "$HOME/mango-mcp"
exec ./mango-mcp-server/target/release/mango-mcp-server >> logs/mcp-"$PORT".log 2>&1
