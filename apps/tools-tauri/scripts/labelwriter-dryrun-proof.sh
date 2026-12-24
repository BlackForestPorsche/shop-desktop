#!/usr/bin/env bash
# Cap’n must-pass: prove LabelWriter **paper path** without sending paper.
# Hits Electron-identical :8080 (or BF_LABELS_PORT): /health, /api/printer,
# /api/print-ro?dryRun=1, /api/print?dryRun=1. Aborts if any response claims printed:true.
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
OUT="${BF_LABELS_PROOF_OUT:-/tmp/bf-labelwriter-dryrun-proof-$(date +%Y%m%d-%H%M%S).json}"
export BF_LABELS_DRY_RUN=1

fail() { echo "PROOF FAIL: $*" >&2; exit 2; }

if ! curl -fsS "${BASE}/health" >/dev/null; then
  fail "Labels not healthy on ${BASE}/health — start Tauri first (solo :8080)."
fi

health="$(curl -fsS "${BASE}/health")"
echo "$health" | grep -q '"ok"[[:space:]]*:[[:space:]]*true' || fail "health not ok: $health"
# Prefer livePrintEnabled false under BF_LABELS_DRY_RUN when server honors env.
printer="$(curl -fsS "${BASE}/api/printer" -H "Origin: https://shop.blackforestautomotive.com" \
  -H "X-Blackforest-Bridge-Secret: ${labels_secret}")"
echo "$printer" | grep -Eq '"queue"|"queuePresent"|"sizes"' || fail "printer JSON missing Electron keys: $printer"

ro_payload='{"event":"create-ro","lastName":"ProofTest","model":"911","roNumber":"RO-PROOF-1","dryRun":true}'
ro="$(curl -fsS -X POST "${BASE}/api/print-ro?dryRun=1" \
  -H "Content-Type: application/json" \
  -H "Origin: https://shop.blackforestautomotive.com" \
  -H "X-Blackforest-Bridge-Secret: ${labels_secret}" \
  --data "$ro_payload" || true)"
echo "$ro" | grep -qi '"printed"[[:space:]]*:[[:space:]]*true' && fail "print-ro claimed printed=true: $ro"
echo "$ro" | grep -q '"ok"[[:space:]]*:[[:space:]]*true' || fail "print-ro not ok: $ro"
echo "$ro" | grep -qi '"dryRun"[[:space:]]*:[[:space:]]*true' || fail "print-ro missing dryRun:true: $ro"
echo "$ro" | grep -q '"lines"' || fail "print-ro missing lines: $ro"
echo "$ro" | grep -q '"doc"' || fail "print-ro missing Electron doc: $ro"
echo "$ro" | grep -q '"mediaKey"' || fail "print-ro doc missing mediaKey: $ro"
echo "$ro" | grep -q '"blocks"' || fail "print-ro doc missing blocks: $ro"

# Minimal PNG (1x1) — dry-run must accept and never spool.
png_file="$(mktemp /tmp/bf-label-proof-XXXXXX.png)"
python3 - <<'PY' "$png_file"
import base64, sys
path = sys.argv[1]
data = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
open(path, "wb").write(data)
PY
print_resp="$(curl -fsS -X POST "${BASE}/api/print?dryRun=1" \
  -H "Content-Type: application/octet-stream" \
  -H "Origin: https://shop.blackforestautomotive.com" \
  -H "X-Blackforest-Bridge-Secret: ${labels_secret}" \
  -H "X-Page-Size: w79h252" \
  --data-binary @"$png_file" || true)"
rm -f "$png_file"
echo "$print_resp" | grep -qi '"printed"[[:space:]]*:[[:space:]]*true' && fail "print claimed printed=true: $print_resp"
echo "$print_resp" | grep -q '"ok"[[:space:]]*:[[:space:]]*true' || fail "print not ok: $print_resp"
echo "$print_resp" | grep -qi '"dryRun"[[:space:]]*:[[:space:]]*true' || fail "print missing dryRun:true: $print_resp"

# Editor HTML (Cap’n Print UI) on /
html="$(curl -fsS "${BASE}/" | head -c 400)"
echo "$html" | grep -qi '<html\|script\|label' || fail "Labels editor HTML missing on /"

# Desk extension status (Electron parity; may report missing label-connect — still ok:true).
desk_ext="$(curl -fsS "${BASE}/api/desk-extension" -H "Host: 127.0.0.1:${PORT}" \
  -H "X-Blackforest-Bridge-Secret: ${labels_secret}" || true)"
echo "$desk_ext" | grep -q '"ok"[[:space:]]*:[[:space:]]*true' || fail "desk-extension not ok: $desk_ext"
echo "$desk_ext" | grep -q 'updateEndpoint' || fail "desk-extension missing updateEndpoint: $desk_ext"

# Real QR matrix (not all-zero stub).
qr="$(curl -fsS "${BASE}/api/qr?text=BF" -H "Origin: https://shop.blackforestautomotive.com" \
  -H "X-Blackforest-Bridge-Secret: ${labels_secret}" || true)"
echo "$qr" | grep -q '"size"' || fail "qr missing size: $qr"
echo "$qr" | grep -q '"cells"' || fail "qr missing cells: $qr"
# At least one dark module (JSON array of 0/1 — not the stub all-zeros).
python3 - <<'PY' "$qr" || fail "qr cells look empty: $qr"
import json, sys
raw = sys.argv[1]
data = json.loads(raw)
cells = data.get("cells") or []
assert any(int(c) == 1 for c in cells), cells[:20]
assert int(data.get("size") or 0) >= 21
PY

cat >"$OUT" <<EOF
{
  "at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "host": "$(hostname)",
  "base": "$BASE",
  "livePrint": false,
  "proof": "pass",
  "checks": ["health", "printer-electron-keys", "print-ro-dryRun", "print-ro-doc", "print-dryRun", "editor-html", "desk-extension", "qr"],
  "note": "No paper. Cap’n live print remains default when BF_LABELS_DRY_RUN unset."
}
EOF

echo "LabelWriter dry-run proof PASS → $OUT" >&2
cat "$OUT"
