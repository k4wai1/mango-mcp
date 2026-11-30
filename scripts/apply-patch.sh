#!/bin/sh
# Copy the mango-mcp agent module into a MangoWC checkout and apply the minimal
# upstream hooks. Idempotent: re-running on an already patched tree is a no-op.
#
# Usage: scripts/apply-patch.sh <path-to-mango-checkout>
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
AGENT="$ROOT/agent"
HOOKS="$ROOT/patches/mango-hooks.patch"

usage() {
	echo "usage: $0 <path-to-mango-checkout>" >&2
	exit 2
}

[ "$#" -eq 1 ] || usage
MANGO=$1

[ -d "$MANGO" ] || {
	echo "FAIL: $MANGO is not a directory" >&2
	exit 1
}
[ -f "$MANGO/meson.build" ] && [ -f "$MANGO/src/main.c" ] || {
	echo "FAIL: $MANGO does not look like a MangoWC checkout" >&2
	exit 1
}
[ -f "$AGENT/src/agent.c" ] && [ -f "$AGENT/include/mango/agent/agent.h" ] || {
	echo "FAIL: missing agent sources under $AGENT" >&2
	exit 1
}
[ -f "$HOOKS" ] || {
	echo "FAIL: missing $HOOKS" >&2
	exit 1
}

mkdir -p "$MANGO/src/agent" "$MANGO/include/mango/agent"
cp "$AGENT/src/agent.c" "$MANGO/src/agent/agent.c"
cp "$AGENT/include/mango/agent/agent.h" "$MANGO/include/mango/agent/agent.h"
echo "ok: agent module copied into $MANGO"

# git apply works inside and outside a git repository. Reverse-check first so
# the script can be re-run without touching an already patched checkout.
if git -C "$MANGO" apply --reverse --check "$HOOKS" >/dev/null 2>&1; then
	echo "ok: upstream hooks already applied"
elif git -C "$MANGO" apply --check "$HOOKS" >/dev/null 2>&1; then
	git -C "$MANGO" apply "$HOOKS"
	echo "ok: upstream hooks applied"
else
	echo "FAIL: $HOOKS does not apply cleanly; the checkout is dirty or modified" >&2
	exit 1
fi

echo "done: $MANGO is ready to build (meson setup build --buildtype=release)"
