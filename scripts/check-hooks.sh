#!/bin/sh
# Guard for goal.md 4.1: keep the glue in upstream MangoWC files minimal.
# Counts added lines in patches/mango-hooks.patch that CALL agent_* outside the
# agent module (agent/ holds the real sources and is not part of this patch).
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
PATCH="$ROOT/patches/mango-hooks.patch"
[ -f "$PATCH" ] || { echo "FAIL: $PATCH not found"; exit 1; }

COUNT=$(awk '
  /^diff --git / { f = $3; sub(/^a\//, "", f) }
  /^\+[^+]/ && f !~ /^src\/agent\// && f !~ /^include\/mango\/agent\// && /agent_[a-z_]+\(/ { n++ }
  END { print n + 0 }
' "$PATCH")

echo "agent_* call lines outside the agent module: $COUNT (limit 100)"
if [ "$COUNT" -ge 100 ]; then
	echo "FAIL: upstream glue is too large; move logic into src/agent/"
	exit 1
fi
