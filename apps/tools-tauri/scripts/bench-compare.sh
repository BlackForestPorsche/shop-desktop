#!/usr/bin/env bash
# Prove-the-win harness: RSS + cold-ish startup for Tauri tools-services vs Electron bridge path.
# Default = Electron-identical solo ports (:8788 / :8080). Dual-run: BF_SIDE_BY_SIDE=1.
# Run on a desk (A8). Does not print secrets. Writes JSON under /tmp or $BF_BENCH_OUT.
# Paste results into BENCHES.md / Cap’n parity before cutover.

set -euo pipefail

OUT="${BF_BENCH_OUT:-/tmp/bf-tools-bench-$(date +%Y%m%d-%H%M%S).json}"
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
TAURI_BIN="${BF_TAURI_SERVICES_BIN:-$ROOT/apps/tools-tauri/src-tauri/target/release/tools-services}"
SAMPLES="${BF_BENCH_SAMPLES:-3}"

rss_kb() {
  local pid="$1"
  if [[ -r "/proc/$pid/status" ]]; then
    awk '/VmRSS:/ {print $2}' "/proc/$pid/status"
  else
    echo 0
  fi
}

time_ms() {
  python3 - <<'PY'
import time; print(int(time.time()*1000))
PY
}

bench_one() {
  local name="$1"
  shift
  local start end pid rss
  start="$(time_ms)"
  "$@" >/tmp/bf-bench-"$name".log 2>&1 &
  pid=$!
  # Wait until health answers or 15s
  for _ in $(seq 1 75); do
    if curl -fsS "http://127.0.0.1:${BF_DESK_BRIDGE_PORT}/health" >/dev/null 2>&1; then
      break
    fi
    sleep 0.2
  done
  end="$(time_ms)"
  rss="$(rss_kb "$pid")"
  kill "$pid" >/dev/null 2>&1 || true
  wait "$pid" 2>/dev/null || true
  echo "{\"name\":\"$name\",\"startupMs\":$((end-start)),\"rssKb\":$rss,\"pid\":$pid}"
}

echo "Building release tools-services (if needed)…" >&2
(cd "$ROOT/apps/tools-tauri" && cargo build --release --bin tools-services --manifest-path src-tauri/Cargo.toml) >&2

# Solo / cutover = Electron ports unless dual-run forced.
if [[ "${BF_SIDE_BY_SIDE:-0}" == "1" ]]; then
  export BLACKFOREST_TAURI_CUTOVER="${BLACKFOREST_TAURI_CUTOVER:-0}"
  export BF_DESK_BRIDGE_PORT="${BF_DESK_BRIDGE_PORT:-8789}"
  export BF_LABELS_PORT="${BF_LABELS_PORT:-8081}"
else
  export BLACKFOREST_TAURI_CUTOVER="${BLACKFOREST_TAURI_CUTOVER:-1}"
  export BF_SIDE_BY_SIDE=0
  export BF_DESK_BRIDGE_PORT="${BF_DESK_BRIDGE_PORT:-8788}"
  export BF_LABELS_PORT="${BF_LABELS_PORT:-8080}"
fi
export BF_TOOLS_ROOT="$ROOT"
export BF_LABELS_NATIVE="${BF_LABELS_NATIVE:-1}"
export BF_LABELS_DRY_RUN="${BF_LABELS_DRY_RUN:-1}"

results="["
first=1
for i in $(seq 1 "$SAMPLES"); do
  # free ports
  fuser -k "${BF_DESK_BRIDGE_PORT}/tcp" >/dev/null 2>&1 || true
  fuser -k "${BF_LABELS_PORT}/tcp" >/dev/null 2>&1 || true
  sleep 0.5
  line="$(bench_one "tauri-services-$i" "$TAURI_BIN")"
  if [[ $first -eq 1 ]]; then results+="$line"; first=0; else results+=",$line"; fi
done
results+="]"

cat >"$OUT" <<EOF
{
  "at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "host": "$(hostname)",
  "bridgePort": ${BF_DESK_BRIDGE_PORT},
  "labelsPort": ${BF_LABELS_PORT},
  "sideBySide": ${BF_SIDE_BY_SIDE:-0},
  "note": "Compare Electron separately (Main VmRSS + cold /health). Paste into apps/tools-tauri/BENCHES.md before cutover.",
  "samples": $results
}
EOF

echo "Wrote $OUT" >&2
cat "$OUT"
