# Prove-the-win: RSS + startup (must-pass #10)

Cap’n bar: paste real desk numbers before cutover. Electron stays shipping default until Tauri is not heavier/slower in a way that hurts the shop.

## Solo ports (Electron-identical)

Bench and soak against **`:8788` Desk** + **`:8080` Labels** unless dual-running.

```bash
# Tauri in-process services (release)
BF_SIDE_BY_SIDE=0 BLACKFOREST_TAURI_CUTOVER=1 \
  BF_DESK_BRIDGE_PORT=8788 BF_LABELS_PORT=8080 \
  ./apps/tools-tauri/scripts/bench-compare.sh
```

Script writes JSON (`BF_BENCH_OUT` or `/tmp/bf-tools-bench-*.json`) with `startupMs` + `rssKb` samples.

## Electron compare (same desk, same moment)

1. Quit Tauri; start Electron Tools as usual (Desk `:8788`).
2. Note Main process RSS:

```bash
# Linux
pgrep -af 'blackforest-tools|Black Forest Tools' | head
# then for the main PID:
awk '/VmRSS:/ {print $2}' /proc/<pid>/status
```

3. Cold-ish open → first Desk `/health` 200: stopwatch or:

```bash
start=$(date +%s%3N)
until curl -fsS http://127.0.0.1:8788/health >/dev/null; do sleep 0.1; done
echo $(( $(date +%s%3N) - start ))
```

## Paste template (parity / Cap’n)

| Desk | Build SHA | Tauri startup ms (avg) | Tauri RSS KiB | Electron startup ms | Electron RSS KiB | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| logan-a8 | | | | | | pirate Soft / idle |

Hold cutover if Tauri Hard-freezes or RSS is wildly worse under Soft load with pirate on.

## Related soaks

- Labels paper path **without paper**: `scripts/labelwriter-dryrun-proof.sh`
- Create RO dry-run rounds: `scripts/create-ro-soak.sh`
