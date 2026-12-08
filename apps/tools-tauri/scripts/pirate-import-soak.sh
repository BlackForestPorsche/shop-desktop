#!/usr/bin/env bash
# Dry pirate Local Storage import soak — fixture blobs only.
# Never prints save body. No Cap’n. No live paper.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
OUT="${BF_PIRATE_SOAK_OUT:-/tmp/bf-pirate-import-soak-$(date +%Y%m%d-%H%M%S).json}"
export BF_PIRATE_SOAK_OUT="$OUT"

echo "== build pirate-import-soak ==" >&2
(cd "$ROOT/apps/tools-tauri" && cargo build --release --bin pirate-import-soak --manifest-path src-tauri/Cargo.toml) >&2

"$ROOT/apps/tools-tauri/src-tauri/target/release/pirate-import-soak"
