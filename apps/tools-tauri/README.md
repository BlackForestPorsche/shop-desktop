# Black Forest Tools — Tauri demo

Rust/Tauri shell meant as a **full Electron replacement** for desk production behavior. The shop website stays React and is loaded live.

**Electron at the repo root remains the shipping product** (`npm start`). This folder is the cutover demo.

- Parity matrix (Project store): `docs/tools-tauri-parity.md`
- **Public download / asset names:** [`RELEASE_ASSETS.md`](./RELEASE_ASSETS.md)

## Platform compatibility

| OS | Webview | Package CI produces | Notes |
| --- | --- | --- | --- |
| **Linux x86_64** | WebKitGTK 4.1 | AppImage (+ deb) | Manjaro / Ubuntu desks; cloud headless via `tools-services` |
| **Windows x86_64** | WebView2 | NSIS Setup `.exe` | Same desk class as Electron Setup |
| macOS | — | not packaged here | Out of cutover scope |

GitHub Actions: `.github/workflows/build-tauri.yml` (jobs `tauri-linux` + `tauri-windows` → floating tag `tauri-demo`).

## What runs

| Piece | Port / path | Status |
| --- | --- | --- |
| Desk session bridge | `127.0.0.1:8788` (+ `::1`) | Full Desk API |
| Labels print server | `127.0.0.1:8080` | Adopt or spawn vendored `../../labels` |
| Shop window | live shop URL | Tauri WebView |
| Menus / revision / Check for updates | native menu | Present; update channel still demo-grade |
| Autostart | plugin + scripts note | Feasible; installers still Electron |
| Pirate idle overlay | shell | **Not ported — blocking cutover** |

Labels/DYMO rules are unchanged: never set the OS default printer (HP9130e stays default).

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

Smoke:

```bash
curl -s http://127.0.0.1:8788/health | jq .
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8080/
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
- `BLACKFOREST_DESK_BRIDGE_PORT` / `BF_DESK_BRIDGE_PORT` — bridge port (default `8788`)
- `LABELS_PORT` / `BF_LABELS_PORT` — Labels port (default `8080`)
- `BF_TOOLS_ROOT` — repo root containing `labels/` (default: two levels up from the binary crate)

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
