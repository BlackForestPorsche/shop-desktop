# Tauri updater + code signing (cutover blocker)

Cap’n must-pass #6. **Do not claim cutover-ready until shop PCs get signed builds** (no SmartScreen / Gatekeeper scare) and the updater channel can roll forward/back.

## Channel

| Item | Value |
| --- | --- |
| Floating tag | `tauri-demo` (preview) → later `latest-tauri` / version tags at cutover |
| Windows asset | `Black.Forest.Tools-Tauri-Setup.exe` |
| Linux asset | `Black.Forest.Tools-Tauri.AppImage` |
| Hop today | Electron Settings downloads those URLs when public (no Tauri updater plugin required for hop) |

## Windows code-sign

1. Obtain Authenticode cert (org EV preferred for fewer SmartScreen blocks).
2. CI secrets (names only — never paste values in chat):
   - `WINDOWS_CERTIFICATE` (base64 PFX) or Azure Trusted Signing creds
   - `WINDOWS_CERTIFICATE_PASSWORD`
3. Wire `tauri.conf.json` → `bundle.windows.certificateThumbprint` / CI `signtool` after NSIS build.
4. Smoke: fresh shop PC install must not show unknown-publisher scare.

## Tauri updater plugin (next)

Scaffold when secrets exist:

```json
"plugins": {
  "updater": {
    "pubkey": "<minisign public key>",
    "endpoints": [
      "https://github.com/BlackForestPorsche/shop-desktop/releases/latest/download/tauri-update.json"
    ]
  }
}
```

- Generate keypair offline; store private key in CI secret `TAURI_SIGNING_PRIVATE_KEY`.
- Publish `tauri-update.json` beside `tauri-demo` assets each Build Tauri run.
- Rollback: keep previous asset on tag; prefer marker delete returns desks to Electron.

## Linux

AppImage is unsigned-by-default; optional GPG detach-sig for desks that verify. Manjaro crew already trusts org GitHub releases for Electron — match that bar, then tighten.

## Status

| Piece | Status |
| --- | --- |
| Public `tauri-demo` URLs | blocking on CI publish |
| Electron → Tauri hop download | done (code) |
| Authenticode | **blocking** (needs org cert in CI) |
| Tauri updater plugin + pubkey | **plan** (scaffold here; enable after keys) |
| Rollback via prefer-marker | done |
