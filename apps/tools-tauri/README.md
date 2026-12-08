# Black Forest Tools — Tauri demo

Rust/Tauri shell meant as a **full Electron replacement** for desk production behavior. The shop website stays React and is loaded live. Prefer **one in-app Rust binary** (Desk bridge, Labels path, pirate) — no extra always-on side helpers when avoidable.

**Electron at the repo root remains the shipping product** (`npm start`). This folder is the cutover demo. Cap’n holds Grok paste.

- Parity matrix (Project store): `docs/tools-tauri-parity.md` (bot must-pass rows)
- **Public download / asset names:** [`RELEASE_ASSETS.md`](./RELEASE_ASSETS.md)

## Platform compatibility

| OS | Webview | Package CI produces | Notes |
| --- | --- | --- | --- |
| **Linux x86_64** | WebKitGTK 4.1 | AppImage (+ deb) | Manjaro / Ubuntu desks; cloud headless via `tools-services` |
| **Windows x86_64** | WebView2 | NSIS Setup `.exe` | Same desk class as Electron Setup |
| macOS | — | not packaged here | Out of cutover scope; Desk browser extension covers Mac gap for bots |

GitHub Actions: `.github/workflows/build-tauri.yml` (jobs `tauri-linux` + `tauri-windows` → floating tag `tauri-demo`).

## What runs

| Piece | Port / path | Status |
| --- | --- | --- |
| Desk session bridge | **`:8788`** like Electron (side-by-side `:8789` only while dual-running) | Full Desk API in Rust, auto on launch |
| Labels print server | **`:8080`** like Electron (side-by-side `:8081` only while dual-running) | In-process Rust HTTP auto on launch; live print like Electron. Prefer-Tauri cutover stops user `labels.service` so Desk/shop keep hitting `:8080` |
| Shop window | live shop URL | Tauri WebView + origin allowlist |
| Menus / revision / Check for updates | native menu | Present; signing/updater still blocking |
| Autostart / single-instance / window pos | plugin + lock + state file | Present |
| Pirate idle / combat | in-process bundle | Ported |
| Crash/ops log | `tools-tauri.log` (redacted) | For nightly backup |

Labels/DYMO rules are unchanged: never set the OS default printer (HP9130e stays default).

**ImageMagick (product PNG Print):** Rust `POST /api/print` converts the Labels editor PNG → PDF with `magick` or `convert` before silent CUPS. Create RO (`/api/print-ro`) builds PDF in-process and does **not** need ImageMagick. Install ImageMagick on the desk (`pacman -S imagemagick` / `apt install imagemagick`), or set `BF_LABELS_NATIVE=0` to fall back to Node Labels (pdf-lib). `/health` and `/api/printer` report `imageMagick: true|false`.

**Desk** stays a **browser** extension talking to the in-app bridge (not a Chrome extension loaded inside the WebView).

## Side-by-side (A8 week)

Install next to Electron without clashing:

| Service | Electron / solo / Prefer-Tauri cutover | Dual-run only (`BF_SIDE_BY_SIDE=1`, or auto when Electron owns ports **and** prefer marker is off) |
| --- | --- | --- |
| Desk bridge | `:8788` | `:8789` |
| Labels | `:8080` (in-process; cutover stops user `labels.service` first) | `:8081` (+ `:8080` compat when free) |

Prefer-Tauri / `BLACKFOREST_TAURI_CUTOVER=1` forces Electron ports so Desk Check again / shop Print hit the same `:8080`/`:8788` as Tauri. Solo Tauri matches Electron. Force dual-run:

```bash
BF_SIDE_BY_SIDE=1
```

## One-click downloads (after CI publish)

Stable public URLs (not `releases/latest` — that is Electron):

- Windows: `…/releases/download/tauri-demo/Black.Forest.Tools-Tauri-Setup.exe`
- Linux: `…/releases/download/tauri-demo/Black.Forest.Tools-Tauri.AppImage`

Shop Downloads UI is edited in **`blackforest-tools`** (sibling worker), linking these names.

## Linux demo (cloud VM / Manjaro)

### Services only (no display)

```bash
cd apps/tools-tauri
npm install
BF_TOOLS_ROOT="$(cd ../.. && pwd)" npm run services
```

Smoke (solo Electron-port defaults; Desk Check again uses `:8788`):

```bash
curl -s http://127.0.0.1:8788/health | jq .
curl -s http://127.0.0.1:8080/health | jq .
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8080/   # Labels editor HTML
```

### Full window

Needs WebKitGTK 4.1 + a display:

```bash
cd apps/tools-tauri
npm install
npm run dev
```

Env overrides:

- `BF_SHOP_URL` / `BLACKFOREST_SHOP_URL` — shop home (default production shop)
- `BLACKFOREST_DESK_BRIDGE_PORT` / `BF_DESK_BRIDGE_PORT` — bridge port (solo/cutover `8788`; dual-run `8789`)
- `LABELS_PORT` / `BF_LABELS_PORT` — Labels port (solo/cutover `8080`; dual-run `8081`)
- `BF_SIDE_BY_SIDE` / `BLACKFOREST_TAURI_CUTOVER` — side-by-side on/off
- `BF_LABELS_DRY_RUN=1` — no LabelWriter paper (agent soaks / proofs)
- `BF_SKIP_GLOBAL_SHORTCUT=1` — skip global lock hotkey (headless / CI)
- `BF_TOOLS_ROOT` — repo root containing `labels/`
- `BF_TOOLS_LOG_DIR` — crash/ops log folder
- `BF_NATIVE_ORIGIN_ALLOWLIST` — extra comma-separated origins for native invoke

## Windows build path

On a Windows desk (or `windows-latest` CI) with WebView2 + Rust:

```bat
cd apps\tools-tauri
npm install
npx tauri build --bundles nsis
```

Retarget Setup / Start Menu shortcuts only after Cap’n signs off cutover.

## Tests

```bash
npm run test:rust
```

Bridge route tests do not need a GUI.

### Overnight dry-run pack (no paper)

```bash
./scripts/overnight-dryrun-checklist.sh
./scripts/labelwriter-dryrun-proof.sh
./scripts/create-ro-soak.sh
./scripts/ro-pdf-dryrun-dump.sh   # 30252 PDF layout dump (Electron turn+90°)
```

Pirate save import from Electron Local Storage is automatic on Tauri boot (`migrate_pirate`).
