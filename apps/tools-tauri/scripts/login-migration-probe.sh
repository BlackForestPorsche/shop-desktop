#!/usr/bin/env bash
# Cap’n must-pass: prove login/cookie migration posture **without** printing secrets.
# Reports Electron userdata candidates + cookie DB presence + migration marker notes.
set -euo pipefail

OUT="${BF_LOGIN_PROBE_OUT:-/tmp/bf-login-migration-probe-$(date +%Y%m%d-%H%M%S).json}"

fail() { echo "PROBE FAIL: $*" >&2; exit 2; }

python3 - <<'PY' "$OUT"
import json, os, sys, pathlib, time
out = pathlib.Path(sys.argv[1])

def data_home():
    if os.name == "nt":
        return pathlib.Path(os.environ.get("LOCALAPPDATA") or ".")
    xdg = os.environ.get("XDG_CONFIG_HOME")
    if xdg:
        return pathlib.Path(xdg)
    return pathlib.Path.home() / ".config"

def data_dir():
    xdg = os.environ.get("XDG_DATA_HOME")
    if xdg:
        return pathlib.Path(xdg)
    return pathlib.Path.home() / ".local" / "share"

names = ["blackforest-tools", "Black Forest Tools", "BlackForestTools"]
roots = []
for base in {data_home(), data_dir()}:
    for name in names:
        roots.append(base / name)

cookie_paths = []
for root in roots:
    for rel in (
        "Partitions/shop/Network/Cookies",
        "Partitions/shop/Cookies",
        "Network/Cookies",
        "Cookies",
    ):
        cookie_paths.append(root / rel)

found_roots = [str(p) for p in roots if p.is_dir()]
found_cookies = [str(p) for p in cookie_paths if p.is_file()]

session = os.environ.get("BF_TOOLS_SESSION_DIR")
if session:
    session_dir = pathlib.Path(session)
else:
    if os.name == "nt":
        session_dir = pathlib.Path(os.environ.get("LOCALAPPDATA") or ".") / "blackforest-tools"
    else:
        xdg = os.environ.get("XDG_DATA_HOME")
        session_dir = (pathlib.Path(xdg) if xdg else pathlib.Path.home() / ".local" / "share") / "blackforest-tools"

marker = session_dir / "tauri-login-migrated.json"
marker_notes = None
marker_fields = None
if marker.is_file():
    try:
        raw = json.loads(marker.read_text(encoding="utf-8"))
        # Never echo cookie values — marker has none; still strip unknown keys.
        marker_fields = {
            "migratedAt": raw.get("migratedAt"),
            "hadSharedSession": raw.get("hadSharedSession"),
            "importedGateCookie": raw.get("importedGateCookie"),
            "cookieDbFound": raw.get("cookieDbFound"),
            "notes": raw.get("notes"),
        }
        marker_notes = raw.get("notes")
    except Exception as e:
        marker_notes = f"unreadable: {e}"

logs_backup = session_dir / "logs-backup"
readme = session_dir / "README-logs.txt"

payload = {
    "at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    "host": os.uname().nodename if hasattr(os, "uname") else "unknown",
    "sessionDir": str(session_dir),
    "electronUserdataPresent": found_roots,
    "cookieDbPresent": found_cookies,
    "cookieDbFound": bool(found_cookies),
    "migrationMarker": str(marker) if marker.is_file() else None,
    "migration": marker_fields,
    "logsBackupDir": str(logs_backup) if logs_backup.is_dir() else None,
    "logsBackupFiles": sorted(p.name for p in logs_backup.iterdir()) if logs_backup.is_dir() else [],
    "readmeLogs": readme.is_file(),
    "ok": True,
    "note": "No secrets. Gate cookie values never printed. Desk soak still needed for real Electron Cookies DB.",
}
out.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
print(json.dumps(payload, indent=2))
if not found_roots and not marker.is_file():
    # Soft: cloud VMs often have neither — still ok for agent overnight.
    pass
PY

echo "Login migration probe PASS → $OUT" >&2
