# Tauri Tools — public release asset contract

**Audience:** shop site Downloads (`blackforest-tools`) and desk install docs.  
**Owner of site UI:** separate PR on `blackforest-tools` (do not edit that repo from the shop-desktop Tauri worker).  
**Shipping default:** Electron Tools Setup / Linux git install remain primary until Cap’n cutover (Portable is retired).  
**Labels PNG Print:** AppImage embeds in-process `printpdf` (no host ImageMagick required). ImageMagick remains an optional fallback. Create RO PDF is always in-process.

## Compatibility

| Target | Runtime | Package | Status |
| --- | --- | --- | --- |
| **Linux x86_64** | WebKitGTK 4.1 | AppImage (primary), optional `.deb` | Supported — CI job `tauri-linux` |
| **Windows x86_64** | WebView2 | NSIS Setup `.exe` | Supported — CI job `tauri-windows` |
| macOS | WKWebView | not in this cutover demo | Out of scope |

Same Rust codebase (`apps/tools-tauri`). Linux and Windows are first-class; both are built in GitHub Actions (`.github/workflows/build-tauri.yml`).

## Floating release channel

CI publishes (and replaces) assets on a **fixed tag**, separate from Electron’s `windows-*` tags:

| | |
| --- | --- |
| Tag | `tauri-demo` |
| Release title | Black Forest Tools (Tauri demo) |

Do **not** use `releases/latest/download/…` for Tauri — `latest` is owned by Electron Windows builds.

## One-click URLs (public, no GitHub sign-in)

Stable names — CI renames Tauri’s versioned outputs to these filenames before upload:

| Platform | Asset file name | Direct download URL |
| --- | --- | --- |
| Windows Setup | `Black.Forest.Tools-Tauri-Setup.exe` | `https://github.com/BlackForestPorsche/shop-desktop/releases/download/tauri-demo/Black.Forest.Tools-Tauri-Setup.exe` |
| Linux AppImage | `Black.Forest.Tools-Tauri.AppImage` | `https://github.com/BlackForestPorsche/shop-desktop/releases/download/tauri-demo/Black.Forest.Tools-Tauri.AppImage` |

Optional (uploaded when the Linux job produces it):

| Linux deb | `Black.Forest.Tools-Tauri.deb` | `https://github.com/BlackForestPorsche/shop-desktop/releases/download/tauri-demo/Black.Forest.Tools-Tauri.deb` |

### Suggested site constants (`downloads-page.tsx`)

```ts
const WINDOWS_TAURI_SETUP =
  "https://github.com/BlackForestPorsche/shop-desktop/releases/download/tauri-demo/Black.Forest.Tools-Tauri-Setup.exe";
const LINUX_TAURI_APPIMAGE =
  "https://github.com/BlackForestPorsche/shop-desktop/releases/download/tauri-demo/Black.Forest.Tools-Tauri.AppImage";
```

Wire with the same `FileLink` / `download` attribute pattern as Electron Setup (no `target="_blank"` on file links). Mark the row clearly as **Tauri demo** — Electron Setup stays the primary Tools download.

Until the first green `build-tauri` publish, these URLs may 404; that is expected. Prefer keeping the stable URLs on Downloads (same pattern as historical Setup 404 notes) or show a short “demo build publishing” line.

## What is not a Tauri download

- `Black.Forest.Tools-Setup.exe` — **Electron** (default product; Portable retired)
- Linux `~/shop-desktop` git clone + `npm run install-menu` — **Electron**
- Labels / Desk extension / Dashboard — unchanged

## Local package commands

```bash
# Linux AppImage (on Linux with WebKitGTK)
cd apps/tools-tauri && npm install && npx tauri build --bundles appimage

# Windows NSIS (on Windows with WebView2 + Rust)
cd apps\tools-tauri && npm install && npx tauri build --bundles nsis
```
