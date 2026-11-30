#!/bin/bash
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
MANGO_BIN=${MANGO_BIN:-$ROOT/src/mangowc/build/mango}
MMSG_BIN=${MMSG_BIN:-$ROOT/src/mangowc/build/mmsg}
MCP_BIN=${MCP_BIN:-$ROOT/mcp-mango/mcp-mango}

if [ ! -x "$MANGO_BIN" ]; then
    MANGO_BIN=$(command -v mango || true)
fi
if [ ! -x "$MMSG_BIN" ]; then
    MMSG_BIN=$(command -v mmsg || true)
fi
if [ ! -x "$MANGO_BIN" ]; then
    echo "FAIL: set MANGO_BIN to a mango binary built with the agent module (scripts/apply-patch.sh)"
    exit 1
fi

WORK=$(mktemp -d /tmp/mango-e2e.XXXXXX)
RT=$WORK/runtime
mkdir -p "$RT"
chmod 700 "$RT"

mkdir -p "$WORK/home/.config/mango"
cat > "$WORK/home/.config/mango/config.conf" <<'EOF'
agentlockcolor=0xe01b24ff
agentlockrule=app_id:footC
EOF
export HOME="$WORK/home"

export XDG_RUNTIME_DIR=$RT
export LD_LIBRARY_PATH="$ROOT/src/wlroots/build:$ROOT/src/scenefx/build:/usr/local/lib/x86_64-linux-gnu:/usr/local/lib:${LD_LIBRARY_PATH:-}"
export WLR_BACKENDS=headless
export WLR_HEADLESS_OUTPUTS=1
export WLR_LIBINPUT_NO_DEVICES=1
export WLR_RENDERER_ALLOW_SOFTWARE=1
export WLR_NO_HARDWARE_CURSORS=1

MPID=""
cleanup() {
    [ -n "$MPID" ] && kill "$MPID" 2>/dev/null || true
    pkill -f "mango-e2e.*foot" 2>/dev/null || true
    rm -rf "$WORK"
}
trap cleanup EXIT

setsid "$MANGO_BIN" -d >"$WORK/mango.log" 2>&1 &
MPID=$!
for _ in $(seq 1 100); do
    [ -S "$RT/mango-agent.sock" ] && [ -S "$RT/wayland-0" ] && break
    sleep 0.1
done
if [ ! -S "$RT/mango-agent.sock" ]; then
    echo "FAIL: compositor did not create the agent socket"
    tail -20 "$WORK/mango.log"
    exit 1
fi
if ! kill -0 "$MPID" 2>/dev/null; then
    echo "FAIL: compositor exited during startup"
    tail -40 "$WORK/mango.log"
    exit 1
fi
RSS_BEFORE=$(ps -o rss= -p "$MPID" 2>/dev/null | tr -d ' ' || true)
echo "ok: headless compositor started (pid $MPID, RSS ${RSS_BEFORE} KiB)"

if ! command -v foot >/dev/null 2>&1; then
    echo "FAIL: foot is required for the window E2E test"
    exit 1
fi

setsid foot -a footA -T A -e sh -c "read x; printf '%s' \"\$x\" > $WORK/footA.txt; sleep 300" \
    >"$WORK/footA.log" 2>&1 </dev/null &
setsid foot -a footB -T B -e sh -c "read x; printf '%s' \"\$x\" > $WORK/footB.txt; sleep 300" \
    >"$WORK/footB.log" 2>&1 </dev/null &
setsid foot -a footC -T C -e sh -c "sleep 300" \
    >"$WORK/footC.log" 2>&1 </dev/null &
sleep 2

E2E_RUNTIME=$RT E2E_MANGO_PID=$MPID E2E_MMSG=$MMSG_BIN E2E_MCP=$MCP_BIN \
E2E_FOOT_A=$WORK/footA.txt E2E_FOOT_B=$WORK/footB.txt E2E_WORK=$WORK \
    python3 "$ROOT/mcp-mango/test/e2e.py"

RSS_AFTER=$(ps -o rss= -p "$MPID" 2>/dev/null | tr -d ' ' || true)
echo "ok: compositor RSS before=${RSS_BEFORE} KiB after=${RSS_AFTER} KiB"

