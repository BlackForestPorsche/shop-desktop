#!/usr/bin/env bash
# Create RO **dry-run only** soak against Labels (:8081 default).
# NEVER sends paper. Refuses to run if dryRun is stripped or LIVE_PRINT is forced here.
set -euo pipefail

PORT="${BF_LABELS_PORT:-8081}"
BASE="http://127.0.0.1:${PORT}"
ROUNDS="${BF_RO_SOAK_ROUNDS:-5}"
OUT="${BF_RO_SOAK_OUT:-/tmp/bf-create-ro-soak-$(date +%Y%m%d-%H%M%S).json}"

# Hard safety: this script must never live-print.
if [[ "${BF_LABELS_LIVE_PRINT:-}" == "1" ]]; then
  echo "Refusing: unset BF_LABELS_LIVE_PRINT before running this dry-run soak." >&2
  exit 2
fi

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
