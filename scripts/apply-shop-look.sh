#!/usr/bin/env bash
# Black Forest shop look — explicit one-shot for owned Linux desks (A8 / Manjaro).
# Wallpaper pointer / Roadster slideshow, printer check, Tools autostart, Desk pointers.
# Boot logo / Plymouth is OUT OF SCOPE. No new always-on services.
#
#   bash scripts/apply-shop-look.sh
#   bash scripts/apply-shop-look.sh --yes --json
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
YES=0
JSON=0
SKIP_WALLPAPER=0
SKIP_PRINTERS=0
SKIP_AUTOSTART=0
SKIP_DESK=0

for arg in "$@"; do
  case "$arg" in
    --yes|-y) YES=1 ;;
    --json) JSON=1 ;;
    --skip-wallpaper) SKIP_WALLPAPER=1 ;;
    --skip-printers) SKIP_PRINTERS=1 ;;
    --skip-autostart) SKIP_AUTOSTART=1 ;;
    --skip-desk) SKIP_DESK=1 ;;
    -h|--help)
      sed -n '1,12p' "$0"
      exit 0
      ;;
  esac
done

RESULTS_FILE="$(mktemp)"
trap 'rm -f "$RESULTS_FILE"' EXIT
echo '[]' > "$RESULTS_FILE"

add_result() {
  local id="$1" title="$2" ok_flag="$3" message="$4" hint="${5:-}"
  python3 - "$RESULTS_FILE" "$id" "$title" "$ok_flag" "$message" "$hint" <<'PY'
import json, sys
path, rid, title, ok_flag, message, hint = sys.argv[1:7]
rows = json.load(open(path, encoding="utf-8"))
rows.append({
    "id": rid,
    "title": title,
    "ok": ok_flag == "1",
    "message": message,
    "hint": hint,
})
json.dump(rows, open(path, "w", encoding="utf-8"), separators=(",", ":"))
PY
  if [[ "$ok_flag" == "1" ]]; then
    echo "[OK] $title — $message"
  else
    echo "[!!] $title — $message"
  fi
  [[ -n "$hint" ]] && echo "     $hint"
}

confirm() {
  if [[ "$YES" -eq 1 ]]; then return 0; fi
  echo
  echo "Apply Black Forest shop look on this PC?"
  echo "  • Wallpaper (Roadster slideshow when present; else pointer)"
  echo "  • Printers (HP9130e should stay default; DYMO never default)"
  echo "  • Tools login autostart"
  echo "  • Desk policy pointers (no force-install)"
  echo "Boot logo / Plymouth is out of scope. One-shot only."
  echo
  read -r -p "Type YES to continue: " answer
  [[ "$answer" == "YES" ]]
}

echo "Black Forest — Apply shop look"
echo "Checkout: $ROOT"

if ! confirm; then
  echo "Cancelled — nothing changed."
  if [[ "$JSON" -eq 1 ]]; then
    echo '{"ok":false,"cancelled":true,"results":[]}'
  fi
  exit 2
fi

# --- wallpaper ---
if [[ "$SKIP_WALLPAPER" -eq 0 ]]; then
  ROADSTER="${HOME}/Desktop/Roadster"
  APPLY_SLIDESHOW="${HOME}/.local/bin/apply-roadster-slideshow.sh"
  if [[ -d "$ROADSTER" ]] && [[ -x "$APPLY_SLIDESHOW" ]]; then
    if "$APPLY_SLIDESHOW"; then
      add_result wallpaper Wallpaper 1 \
        "Ran apply-roadster-slideshow.sh for desktop/lock slideshow ($ROADSTER)." \
        "Plymouth / boot logo left alone (out of scope)."
    else
      add_result wallpaper Wallpaper 0 \
        "apply-roadster-slideshow.sh failed." \
        "Set Plasma wallpaper manually to $ROADSTER, or fix the slideshow script."
    fi
  elif [[ -d "$ROADSTER" ]]; then
    add_result wallpaper Wallpaper 1 \
      "Roadster folder present at $ROADSTER — set Plasma wallpaper / lock to that slideshow in System Settings." \
      "Optional helper: ~/.local/bin/apply-roadster-slideshow.sh when installed. Plymouth not touched."
  else
    add_result wallpaper Wallpaper 1 \
      "No Roadster folder yet — skipped wallpaper change." \
      "A8: put Roadster images in ~/Desktop/Roadster and re-run, or set wallpaper manually. Boot logo out of scope."
  fi
fi

# --- printers ---
if [[ "$SKIP_PRINTERS" -eq 0 ]]; then
  if command -v lpstat >/dev/null 2>&1; then
    default_line="$(lpstat -d 2>/dev/null || true)"
    default_name=""
    if [[ "$default_line" =~ system\ default\ destination:\ (.+)$ ]]; then
      default_name="${BASH_REMATCH[1]}"
    fi
    if [[ -z "$default_name" ]]; then
      add_result printers Printers 1 \
        "No CUPS default set yet." \
        "When HP9130e is installed: lpoptions -d HP9130e. Never make LabelWriter the OS default."
    elif echo "$default_name" | grep -Eiq 'dymo|labelwriter|label.?writer'; then
      add_result printers Printers 0 \
        "OS default is $default_name (DYMO/LabelWriter) — shop policy forbids that." \
        "Fix: lpoptions -d HP9130e  (Labels still targets LabelWriter by name)."
    elif echo "$default_name" | grep -Eiq 'HP9130|9130e'; then
      add_result printers Printers 1 \
        "OS default is $default_name (HP9130e policy OK)." \
        "DYMO LabelWriter stays Labels-only."
    else
      add_result printers Printers 1 \
        "OS default is $default_name." \
        "Preferred shop default is HP9130e. DYMO must never be OS default."
    fi
  else
    add_result printers Printers 1 \
      "lpstat not available — skipped printer check." \
      "Install CUPS + HP9130e on shop desks; keep LabelWriter off the OS default."
  fi
fi

# --- autostart ---
if [[ "$SKIP_AUTOSTART" -eq 0 ]]; then
  if bash "$ROOT/scripts/enable-tools-autostart.sh"; then
    add_result autostart Autostart 1 \
      "Black Forest Tools login autostart enabled (systemd --user + XDG)." \
      "Disable: bash scripts/disable-tools-autostart.sh"
  else
    add_result autostart Autostart 0 \
      "enable-tools-autostart.sh failed." \
      "Re-run after a graphical login so the user bus is up."
  fi
fi

# --- desk pointers ---
if [[ "$SKIP_DESK" -eq 0 ]]; then
  state_dir="${XDG_STATE_HOME:-$HOME/.local/state}/blackforest-tools"
  mkdir -p "$state_dir"
  pointer_file="$state_dir/desk-policy-pointers.txt"
  desktop_copy="$HOME/Desktop/Black Forest Desk — install pointers.txt"
  cat > "$pointer_file" <<'EOF'
Black Forest Desk — policy pointers (shop PC)
Generated by Apply shop look. Not a force-install.

Firefox (A8 / Logan)
  • Mozilla-signed Hub XPI → about:addons → Install Add-on From File
  • Real default profile only — never create a new profile
  • Temporary Add-on is not durable

Chrome / Edge
  • https://github.com/BlackForestPorsche/label-connect/releases/latest/download/Black.Forest.Desk-chromium.zip
  • Load unpacked, or OU force-install when CWS ID is ready

Privacy / policy
  • https://shop.blackforestautomotive.com/desk-privacy

Downloads
  • https://shop.blackforestautomotive.com/downloads

Local bridges
  • Tools :8788  ·  Labels :8080
  • Keep Black Forest Tools running on the desk
EOF
  if [[ -d "$HOME/Desktop" ]]; then
    cp -f "$pointer_file" "$desktop_copy" 2>/dev/null || true
  fi
  add_result desk "Desk policy pointers" 1 \
    "Wrote $pointer_file" \
    "Desk is still installed by a person at the desk — this only leaves the checklist."
fi

failed="$(python3 -c "import json; print(sum(1 for r in json.load(open('$RESULTS_FILE', encoding='utf-8')) if not r.get('ok')))")"
ok=1
[[ "$failed" == "0" ]] || ok=0

echo
if [[ "$ok" -eq 1 ]]; then
  echo "Shop look applied."
else
  echo "Shop look finished with $failed issue(s)."
fi

if [[ "$JSON" -eq 1 ]]; then
  python3 -c "
import json
rows = json.load(open('$RESULTS_FILE', encoding='utf-8'))
print(json.dumps({'ok': bool($ok), 'cancelled': False, 'results': rows}, separators=(',', ':')))
"
fi

exit $((1 - ok))
