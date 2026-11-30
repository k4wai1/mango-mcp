#!/bin/sh
# Build the single-file mango-agent-control.patch used by GitHub Releases from
# the real sources in agent/ plus the minimal upstream hooks patch.
#
# The target must be a clean git checkout of the pinned MangoWC tag. The script
# stages the new agent files with `git add -N`, writes the diff, and restores
# the checkout before exiting.
#
# Usage: scripts/build-combined-patch.sh <path-to-mango-checkout> <output.patch>
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
AGENT="$ROOT/agent"
HOOKS="$ROOT/patches/mango-hooks.patch"

usage() {
	echo "usage: $0 <path-to-mango-checkout> <output.patch>" >&2
	exit 2
}

[ "$#" -eq 2 ] || usage
MANGO=$1
OUT=$2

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
git -C "$MANGO" rev-parse --is-inside-work-tree >/dev/null 2>&1 || {
	echo "FAIL: $MANGO must be a git checkout to generate a combined patch" >&2
	exit 1
}
if [ -n "$(git -C "$MANGO" status --porcelain)" ]; then
	echo "FAIL: $MANGO has local changes; use a clean checkout" >&2
	exit 1
fi

cleanup() {
	git -C "$MANGO" reset -q -- \
		src/agent/agent.c include/mango/agent/agent.h >/dev/null 2>&1 || true
	git -C "$MANGO" checkout -q -- . >/dev/null 2>&1 || true
	rm -f "$MANGO/src/agent/agent.c" "$MANGO/include/mango/agent/agent.h"
	rmdir "$MANGO/src/agent" "$MANGO/include/mango/agent" >/dev/null 2>&1 || true
}
trap cleanup EXIT INT TERM

mkdir -p "$MANGO/src/agent" "$MANGO/include/mango/agent"
cp "$AGENT/src/agent.c" "$MANGO/src/agent/agent.c"
cp "$AGENT/include/mango/agent/agent.h" "$MANGO/include/mango/agent/agent.h"
git -C "$MANGO" apply "$HOOKS"

# `git add -N` makes the two new files show up in `git diff` as additions, so
# the result is a normal git-applyable patch with `new file mode` headers.
git -C "$MANGO" add -N src/agent/agent.c include/mango/agent/agent.h
mkdir -p "$(dirname -- "$OUT")"
git -C "$MANGO" diff --no-color --src-prefix=a/ --dst-prefix=b/ >"$OUT"

[ -s "$OUT" ] || {
	echo "FAIL: generated patch is empty" >&2
	exit 1
}
echo "ok: wrote $OUT ($(wc -l <"$OUT") lines)"
