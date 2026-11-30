#!/usr/bin/env bash
# Point Manjaro labels.service at Tools' vendored Labels (shop-desktop/labels).
#
# Legacy ~/label-connect units still hard-code CUPS queue LabelWriter550 and reject
# Desk Create RO + shop Print CORS. After a reboot that stale server owns :8080 again
# unless this unit runs the vendored tree (LabelWriter-550 discovery + Desk CORS).
#
#   bash scripts/install-labels-service.sh
#   bash scripts/install-labels-service.sh --no-start
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENTRY="$ROOT/labels/server.mjs"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
UNIT_NAME="labels.service"
START=1

for arg in "$@"; do
  case "$arg" in
    --no-start) START=0 ;;
    --start) START=1 ;;
  esac
done

if [[ ! -f "$ENTRY" ]]; then
  echo "Vendored Labels server missing at $ENTRY" >&2
  exit 1
fi

bash "$ROOT/scripts/ensure-labels.sh"

mkdir -p "$UNIT_DIR"

cat > "$UNIT_DIR/$UNIT_NAME" <<EOF
[Unit]
Description=Labels (LabelWriter 550) background server
Documentation=file://$ROOT/README.md
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
WorkingDirectory=$ROOT/labels
Environment=HOME=%h
Environment=LABELS_PORT=8080
Environment=PORT=8080
Environment=PATH=%h/.local/bin:/usr/local/bin:/usr/bin:/bin
# Tools vendors Labels under shop-desktop/labels — never ~/label-connect on :8080.
ExecStart=/usr/bin/node $ENTRY
Restart=on-failure
RestartSec=3
TimeoutStopSec=15

[Install]
WantedBy=default.target
EOF

echo "Wrote $UNIT_DIR/$UNIT_NAME → $ENTRY"

if ! command -v systemctl >/dev/null 2>&1; then
  echo "Note: systemctl not available; unit file written but not enabled."
  exit 0
fi

if ! systemctl --user daemon-reload 2>/dev/null; then
  echo "Note: systemd user bus unavailable; unit written. After login:"
  echo "  systemctl --user daemon-reload && systemctl --user enable --now $UNIT_NAME"
  exit 0
fi

systemctl --user enable "$UNIT_NAME" >/dev/null
echo "Enabled systemd --user $UNIT_NAME"

if [[ "$START" -eq 1 ]]; then
  # Restart so a leftover label-connect MainPID is replaced immediately.
  systemctl --user restart "$UNIT_NAME"
  echo "Restarted $UNIT_NAME on :8080"
else
  echo "Start later: systemctl --user restart $UNIT_NAME"
fi
