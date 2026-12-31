#!/usr/bin/env bash
# Create RO **dry-run only** soak against Labels (Electron-identical :8080 default).
# NEVER sends paper. Forces BF_LABELS_DRY_RUN semantics via ?dryRun=1 + body dryRun.
# Cap’n: product live print stays on; only agent soaks use this helper. Dual-run: BF_LABELS_PORT=8081.
set -euo pipefail

PORT="${BF_LABELS_PORT:-8080}"
BASE="http://127.0.0.1:${PORT}"

secret_file="${BF_TOOLS_SESSION_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/blackforest-tools}/desk-bridge-secret"
if [ ! -f "$secret_file" ] && [ -n "${LOCALAPPDATA:-}" ]; then
  secret_file="$LOCALAPPDATA/blackforest-tools/desk-bridge-secret"
fi
labels_secret=""
if [ -f "$secret_file" ]; then
  labels_secret="$(tr -d '\n' < "$secret_file")"
fi
ROUNDS="${BF_RO_SOAK_ROUNDS:-5}"
OUT="${BF_RO_SOAK_OUT:-/tmp/bf-create-ro-soak-$(date +%Y%m%d-%H%M%S).json}"

export BF_LABELS_DRY_RUN=1

if ! curl -fsS "${BASE}/health" >/dev/null; then
  echo "Labels not healthy on ${BASE}/health — start Tauri or Node Labels first." >&2
  exit 1
fi

# dryRun=1 is mandatory in the URL — do not remove.
payload='{"event":"create-ro","lastName":"SoakTest","model":"911 Carrera","roNumber":"RO-SOAK-1","dryRun":true}'
ok=0
fail=0
results="["
first=1
for i in $(seq 1 "$ROUNDS"); do
  start_ms="$(python3 - <<'PY'
import time; print(int(time.time()*1000))
PY
)"
  body="$(curl -fsS -X POST "${BASE}/api/print-ro?dryRun=1" \
    -H "Content-Type: application/json" \
    -H "Origin: https://shop.blackforestautomotive.com" \
  -H "X-Blackforest-Bridge-Secret: ${labels_secret}" \
    --data "$payload" || echo '{"ok":false,"error":"curl_failed"}')"
  end_ms="$(python3 - <<'PY'
import time; print(int(time.time()*1000))
PY
)"
  ms=$((end_ms - start_ms))
  # Must never claim printed:true
  if echo "$body" | grep -qi '"printed"[[:space:]]*:[[:space:]]*true'; then
    echo "ABORT: soak response claimed printed=true — live print leak" >&2
    echo "$body" >&2
    exit 3
  fi
  if echo "$body" | grep -q '"ok"[[:space:]]*:[[:space:]]*true' && ! echo "$body" | grep -qi '"error"'; then
    ok=$((ok + 1))
    status="ok"
  else
    fail=$((fail + 1))
    status="fail"
  fi
  line="{\"i\":$i,\"status\":\"$status\",\"ms\":$ms}"
  if [[ $first -eq 1 ]]; then results+="$line"; first=0; else results+=",$line"; fi
  sleep 0.2
done
results+="]"

cat >"$OUT" <<EOF
{
  "at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "host": "$(hostname)",
  "base": "$BASE",
  "rounds": $ROUNDS,
  "ok": $ok,
  "fail": $fail,
  "livePrint": false,
  "samples": $results
}
EOF

echo "Create RO dry-run soak: ok=$ok fail=$fail → $OUT" >&2
[[ "$fail" -eq 0 ]]
