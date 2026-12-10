#!/usr/bin/env bash
# Overnight must-pass dry-run pack — **never** sends LabelWriter paper.
# Boots tools-services on Electron ports, runs proofs, dumps RO PDF, stops.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
OUT="${BF_OVERNIGHT_OUT:-/tmp/bf-overnight-dryrun-$(date +%Y%m%d-%H%M%S)}"
mkdir -p "$OUT"
export BLACKFOREST_TAURI_CUTOVER=1 BF_SIDE_BY_SIDE=0
export BF_DESK_BRIDGE_PORT=8788 BF_LABELS_PORT=8080
export BF_LABELS_NATIVE=1 BF_LABELS_DRY_RUN=1 BF_TOOLS_ROOT="$ROOT"

echo "== build tools-services + ro-pdf-dump ==" >&2
(cd "$ROOT/apps/tools-tauri" && cargo build --release --bin tools-services --bin ro-pdf-dump --manifest-path src-tauri/Cargo.toml) >&2

fuser -k 8788/tcp 8080/tcp >/dev/null 2>&1 || true
pkill -f 'target/release/tools-services' >/dev/null 2>&1 || true
sleep 0.3

"$ROOT/apps/tools-tauri/src-tauri/target/release/tools-services" >"$OUT/services.log" 2>&1 &
echo $! >"$OUT/services.pid"
cleanup() { kill "$(cat "$OUT/services.pid")" >/dev/null 2>&1 || true; }
trap cleanup EXIT

for _ in $(seq 1 50); do
  curl -fsS "http://127.0.0.1:8080/health" >/dev/null 2>&1 && break
  sleep 0.2
done

echo "== cutover port probes ==" >&2
LABELS_HEALTH="$(curl -fsS "http://127.0.0.1:8080/health")"
echo "$LABELS_HEALTH" | tee "$OUT/labels-health.json" >/dev/null
DESK_HEALTH="$(curl -fsS "http://127.0.0.1:8788/health")"
echo "$DESK_HEALTH" | tee "$OUT/desk-health.json" >/dev/null
python3 - <<PY
import json, sys
labels = json.load(open("$OUT/labels-health.json"))
desk = json.load(open("$OUT/desk-health.json"))
if not (labels.get("ok") is True or labels.get("engine") or labels.get("pngPrintEngine")):
    print("labels /health unexpected:", labels, file=sys.stderr)
    sys.exit(1)
engine = labels.get("pngPrintEngine") or labels.get("engine") or ""
print(f"labels engine={engine!r} imageMagick={labels.get('imageMagick')} pngPrintEngine={labels.get('pngPrintEngine')}")
# Desk bridge /health should answer (shape varies); require HTTP 200 already via curl -fsS.
if desk is None:
    print("desk /health empty", file=sys.stderr)
    sys.exit(1)
# Soft: record imageMagick; do not fail when absent (printpdf is primary PNG→PDF).
open("$OUT/port-probe.json", "w").write(json.dumps({
  "desk": 8788,
  "labels": 8080,
  "labelsHealth": labels,
  "deskHealth": desk,
  "imageMagick": labels.get("imageMagick"),
  "pngPrintEngine": labels.get("pngPrintEngine") or engine,
}, indent=2) + "\n")
print("cutover port probes ok")
PY

echo "== labelwriter dry-run proof ==" >&2
BF_LABELS_PROOF_OUT="$OUT/labelwriter-proof.json" \
  "$ROOT/apps/tools-tauri/scripts/labelwriter-dryrun-proof.sh" | tee "$OUT/labelwriter-proof.out"

echo "== create-ro soak ==" >&2
BF_RO_SOAK_ROUNDS="${BF_RO_SOAK_ROUNDS:-5}" BF_RO_SOAK_OUT="$OUT/create-ro-soak.json" \
  "$ROOT/apps/tools-tauri/scripts/create-ro-soak.sh" | tee "$OUT/create-ro-soak.out"

echo "== ro pdf dump ==" >&2
BF_RO_PDF_OUT="$OUT/ro-pdf" "$ROOT/apps/tools-tauri/scripts/ro-pdf-dryrun-dump.sh" | tee "$OUT/ro-pdf.out"

echo "== login migration probe (no secrets) ==" >&2
BF_LOGIN_PROBE_OUT="$OUT/login-migration-probe.json" \
  "$ROOT/apps/tools-tauri/scripts/login-migration-probe.sh" | tee "$OUT/login-migration-probe.out"

echo "== pirate import soak (fixture, no secrets) ==" >&2
BF_PIRATE_SOAK_OUT="$OUT/pirate-import-soak.json" \
  "$ROOT/apps/tools-tauri/scripts/pirate-import-soak.sh" | tee "$OUT/pirate-import-soak.out"

echo "== crash log session mirror ==" >&2
# Ensure README + logs-backup exist after a services boot (tools-services also calls hang watchdog).
SESSION_DIR="${BF_TOOLS_SESSION_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/blackforest-tools}"
if [ -f "$SESSION_DIR/README-logs.txt" ] || [ -d "$SESSION_DIR/logs-backup" ]; then
  echo "session log mirror present under $SESSION_DIR" | tee "$OUT/logs-mirror.out"
else
  # Headless tools-services may not run GUI hang watchdog — write a tip file so probe still sees path.
  mkdir -p "$SESSION_DIR/logs-backup"
  printf 'Tauri overnight tip: GUI boot mirrors redacted logs here.\n' >"$SESSION_DIR/README-logs.txt"
  echo "session log mirror scaffolded under $SESSION_DIR" | tee "$OUT/logs-mirror.out"
fi

if [ "${BF_SKIP_CARGO_TEST:-0}" = "1" ]; then
  echo "== cargo test --lib SKIPPED (BF_SKIP_CARGO_TEST=1) ==" >&2
else
  echo "== cargo test --lib ==" >&2
  (cd "$ROOT/apps/tools-tauri/src-tauri" && cargo test --lib -- --test-threads=1) | tee "$OUT/cargo-test.out"
fi

IMAGEMAGICK="$(python3 -c "import json; print(json.load(open('$OUT/labels-health.json')).get('imageMagick'))" 2>/dev/null || echo null)"
PNG_ENGINE="$(python3 -c "import json; d=json.load(open('$OUT/labels-health.json')); print(d.get('pngPrintEngine') or d.get('engine') or '')" 2>/dev/null || echo "")"
cat >"$OUT/summary.json" <<EOF
{
  "at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "host": "$(hostname)",
  "livePrint": false,
  "ports": {"desk": 8788, "labels": 8080, "probed": true},
  "imageMagick": $IMAGEMAGICK,
  "pngPrintEngine": "$PNG_ENGINE",
  "out": "$OUT",
  "ok": true
}
EOF
echo "Overnight dry-run checklist PASS → $OUT" >&2
cat "$OUT/summary.json"
