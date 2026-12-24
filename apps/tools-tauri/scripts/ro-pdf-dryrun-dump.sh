#!/usr/bin/env bash
# Cap’n: dump Create RO 30252 PDF + dry-run Labels JSON — **no paper**.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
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
OUT_DIR="${BF_RO_PDF_OUT:-/tmp/bf-ro-pdf-dryrun}"
mkdir -p "$OUT_DIR"
export BF_LABELS_DRY_RUN=1

PDF_OUT="$OUT_DIR/ro-whatcott-911.pdf"
(cd "$ROOT/apps/tools-tauri" && cargo run --quiet --manifest-path src-tauri/Cargo.toml --bin ro-pdf-dump -- "$PDF_OUT")

if curl -fsS "${BASE}/health" >/dev/null 2>&1; then
  payload='{"event":"create-ro","lastName":"Whatcott","model":"911 Carrera","roNumber":"RO-DUMP-1","dryRun":true}'
  body="$(curl -fsS -X POST "${BASE}/api/print-ro?dryRun=1" \
    -H "Content-Type: application/json" \
    -H "Origin: https://shop.blackforestautomotive.com" \
  -H "X-Blackforest-Bridge-Secret: ${labels_secret}" \
    --data "$payload")"
  echo "$body" | grep -qi '"printed"[[:space:]]*:[[:space:]]*true' && {
    echo "ABORT: printed=true" >&2
    exit 3
  }
  echo "$body" >"$OUT_DIR/print-ro-dryrun.json"
else
  echo "Labels :${PORT} not up — PDF dump only (start tools-services for JSON proof)." >&2
fi

echo "RO dry-run dump → $OUT_DIR" >&2
ls -la "$OUT_DIR"
file "$PDF_OUT" 2>/dev/null || true
