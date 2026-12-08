#!/usr/bin/env bash
# Launch the Black Forest Tools window from a git checkout.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ELECTRON="$ROOT/node_modules/electron/dist/electron"
LOG_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/blackforest-tools"
LOG_FILE="$LOG_DIR/launch.log"
PENDING_NPM="$ROOT/.bf-pending-npm"

mkdir -p "$LOG_DIR"

notify_fail() {
  local msg=$1
  echo "$msg" | tee -a "$LOG_FILE" >&2
  if command -v zenity >/dev/null 2>&1; then
    zenity --error --title="Black Forest Tools" --text="$msg" --width=420 2>/dev/null || true
  elif command -v kdialog >/dev/null 2>&1; then
    kdialog --error "$msg" 2>/dev/null || true
  elif command -v notify-send >/dev/null 2>&1; then
    notify-send -u critical "Black Forest Tools" "$msg" 2>/dev/null || true
  fi
}

{
  echo "---- $(date -Is) ----"
  echo "ROOT=$ROOT"
  echo "USER=$USER"
  echo "DISPLAY=${DISPLAY:-}"
  echo "WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-}"
  echo "XDG_SESSION_TYPE=${XDG_SESSION_TYPE:-}"
} >>"$LOG_FILE"

# After Settings → Update and restart: git pull already ran inside Electron; npm
# install waits until this launcher runs so the live binary is not overwritten.
if [[ -f "$PENDING_NPM" ]]; then
  {
    echo "Pending post-update npm install..."
    unset ELECTRON_SKIP_BINARY_DOWNLOAD || true
    unset ELECTRON_RUN_AS_NODE || true
    unset npm_config_platform || true
    unset npm_config_arch || true
    cd "$ROOT"
    if ! npm install; then
      echo "npm install after update failed"
      exit 1
    fi
    rm -f "$PENDING_NPM"
  } >>"$LOG_FILE" 2>&1 || {
    tail_lines="$(tail -n 12 "$LOG_FILE" 2>/dev/null || true)"
    notify_fail "Could not finish the desktop app update (npm install).\n\ncd ~/shop-desktop\nnpm install\nbash scripts/ensure-electron.sh\n\nLog: $LOG_FILE\n\n$tail_lines"
    exit 1
  }
fi

if ! bash "$ROOT/scripts/ensure-electron.sh" >>"$LOG_FILE" 2>&1; then
  tail_lines="$(tail -n 12 "$LOG_FILE" 2>/dev/null || true)"
  notify_fail "Could not download the window runtime. Open a terminal and run:\n\ncd ~/shop-desktop\nbash scripts/ensure-electron.sh\n\nLog: $LOG_FILE\n\n$tail_lines"
  exit 1
fi

# Electron → Tauri hop: prefer marker under shared data dir (same as widget-session).
# Settings → Beta: Tauri (Rust) Tools shell sets this; default remains Electron.
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}/blackforest-tools"
PREFER_TAURI="$DATA_HOME/prefer-tauri-shell"
TAURI_APPIMAGE="$DATA_HOME/tauri-hop/Black.Forest.Tools-Tauri.AppImage"
TAURI_DEV_BIN="$ROOT/apps/tools-tauri/src-tauri/target/release/blackforest-tools-tauri"

# Memory/swap gate: under hard pressure, prefer Electron (logan-a8 freeze residual).
# Override: BF_TAURI_IGNORE_MEM_GATE=1
mem_gate_hard() {
  [[ "${BF_TAURI_IGNORE_MEM_GATE:-}" == "1" ]] && return 1
  [[ "$(uname -s)" == "Linux" ]] || return 1
  [[ -r /proc/meminfo ]] || return 1
  local avail swap_total swap_free swap_used
  avail="$(awk '/^MemAvailable:/ {print $2}' /proc/meminfo)"
  swap_total="$(awk '/^SwapTotal:/ {print $2}' /proc/meminfo)"
  swap_free="$(awk '/^SwapFree:/ {print $2}' /proc/meminfo)"
  swap_used=$(( ${swap_total:-0} - ${swap_free:-0} ))
  # Hard: SwapUsed >= 4GiB or MemAvailable < 768MiB
  if (( swap_used >= 4194304 || avail < 786432 )); then
    echo "mem-gate HARD avail_kib=$avail swap_used_kib=$swap_used — staying on Electron"
    return 0
  fi
  return 1
}

if [[ "${BF_PREFER_TAURI:-}" == "1" || -f "$PREFER_TAURI" ]]; then
  {
    echo "Prefer Tauri shell (marker or BF_PREFER_TAURI=1)"
    if mem_gate_hard; then
      echo "Prefer-Tauri skipped (memory gate) — Electron default until Cap’n clears pressure"
    else
      # Quit any stale claim on :8788 by not starting Electron alongside Tauri.
      if [[ -x "$TAURI_APPIMAGE" ]]; then
        echo "Starting Tauri AppImage: $TAURI_APPIMAGE"
        set +e
        "$TAURI_APPIMAGE" "$@" >>"$LOG_FILE" 2>&1
        status=$?
        set -e
        exit "$status"
      fi
      if [[ -x "$TAURI_DEV_BIN" ]]; then
        echo "Starting Tauri release binary: $TAURI_DEV_BIN"
        set +e
        BF_TOOLS_ROOT="$ROOT" "$TAURI_DEV_BIN" "$@" >>"$LOG_FILE" 2>&1
        status=$?
        set -e
        exit "$status"
      fi
      echo "Prefer-Tauri set but no AppImage/binary yet — falling back to Electron"
    fi
  } >>"$LOG_FILE"
fi

cd "$ROOT"
set +e
"$ELECTRON" "$ROOT" "$@" >>"$LOG_FILE" 2>&1
status=$?
set -e

if [[ $status -ne 0 ]]; then
  notify_fail "Black Forest Tools quit on start (exit $status).\n\nIn a terminal run:\ncd ~/shop-desktop && npm start\n\nLog: $LOG_FILE"
  exit "$status"
fi
