#!/bin/bash
# Prueba accesible de calculadora: 2+3=5 leyendo el árbol AT-SPI.
# Sin OCR, sin screenshots. Si la calculadora no es accesible, falla con mensaje.
set -u
MCP="${MCP:-http://127.0.0.1:51234/mcp}"
LOGDIR="$(dirname "$0")/../logs"
CALC_APP="${CALC_APP:-org.kde.kcalc}"

mcp() { /usr/bin/python3 -c "
import json, sys, urllib.request
p = json.loads(sys.argv[1])
req = urllib.request.Request('$MCP', data=json.dumps(p).encode(),
    headers={'Content-Type': 'application/json', 'Accept': 'application/json, text/event-stream'})
with urllib.request.urlopen(req, timeout=30) as r:
    print(r.read().decode())
" "$1"; }

echo "== 1. Buscar $CALC_APP"
WIN_JSON=$(mcp '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_windows","arguments":{}}}')
WINDOW_ID=$(echo "$WIN_JSON" | /usr/bin/python3 -c "
import json, sys
r = json.load(sys.stdin)['result']['structuredContent']['windows']
cands = [w for w in r if '$CALC_APP' in (w.get('app_id') or '')]
print(cands[0]['id'] if cands else '')
")
[ -z "$WINDOW_ID" ] && { echo "FALLO: $CALC_APP no está en list_windows (¿lanzada? QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 para kcalc)"; exit 1; }
echo "Calculadora ID: $WINDOW_ID"

echo "== 2. Enfocar"
mcp "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"focus_window\",\"arguments\":{\"window_id\":$WINDOW_ID}}}" | /usr/bin/python3 -c "import json,sys; print(json.load(sys.stdin)['result']['structuredContent'])"

echo "== 3. Resumen inicial"
mcp "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"get_accessible_tree_summary\",\"arguments\":{\"window_id\":$WINDOW_ID}}}" > "$LOGDIR/calc-summary-initial.json"
ACC=$(/usr/bin/python3 -c "import json; print(json.load(open('$LOGDIR/calc-summary-initial.json'))['result']['structuredContent'].get('accessible'))")
[ "$ACC" != "True" ] && { echo "FALLO: calculadora no accesible:"; cat "$LOGDIR/calc-summary-initial.json"; exit 1; }
echo "Accesible OK"

echo "== 4. Pulsar 2+3= (invoke_accessible_action, sin coordenadas)"
for key in Two Add Three Equals; do
  echo "-- $key"
  mcp "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"invoke_accessible_action\",\"arguments\":{\"window_id\":$WINDOW_ID,\"element_path\":[\"$key\"],\"action\":\"Press\"}}}" | /usr/bin/python3 -c "import json,sys; print(json.load(sys.stdin)['result']['structuredContent'])"
  sleep 0.3
done

echo "== 5. Leer resultado del árbol"
sleep 0.5
mcp "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"get_accessible_tree_summary\",\"arguments\":{\"window_id\":$WINDOW_ID}}}" > "$LOGDIR/calc-summary-final.json"
RESULT=$(/usr/bin/python3 -c "
import json
sc = json.load(open('$LOGDIR/calc-summary-final.json'))['result']['structuredContent']
texts = sc.get('text_visible') or []
print('TEXT_VISIBLE:', texts)
")
echo "$RESULT"
echo "OK: flujo completo (verificar 5 en text_visible arriba)"
