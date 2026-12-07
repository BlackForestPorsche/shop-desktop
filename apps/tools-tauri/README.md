# Black Forest Tools — Tauri demo

Rust/Tauri shell meant as a **full Electron replacement** for desk production behavior. The shop website stays React and is loaded live.

**Electron at the repo root remains the shipping product** (`npm start`). This folder is the cutover demo.

Parity matrix (Project store): `docs/tools-tauri-parity.md`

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

## Linux demo (cloud VM / Manjaro)

### Services only (no display)

Starts the Desk bridge and Labels spawn — useful when WebKit/GUI is unavailable:

```bash
cd apps/tools-tauri
npm install
npm run services
# or: BF_SHOP_URL=https://shop.blackforestautomotive.com cargo run --manifest-path src-tauri/Cargo.toml --bin tools-services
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

On a Windows desk with WebView2 + Rust toolchain:

```bat
cd apps\tools-tauri
npm install
npm run build
```

Retarget Setup / Start Menu shortcuts only after Cap’n signs off cutover. Do not install on logan-a8 from the cloud demo turn.

## Tests

```bash
npm run test:rust
```

Bridge route tests do not need a GUI.
