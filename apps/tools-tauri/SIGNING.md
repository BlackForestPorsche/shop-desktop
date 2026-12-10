# Tauri updater + code signing (cutover blocker)

Cap’n must-pass #6. **Do not claim cutover-ready until shop PCs get signed builds** (no SmartScreen / Gatekeeper scare) and the updater channel can roll forward/back.

## Channel

| Item | Value |
| --- | --- |
| Floating tag | `tauri-demo` (preview) → later `latest-tauri` / version tags at cutover |
| Windows asset | `Black.Forest.Tools-Tauri-Setup.exe` |
| Linux asset | `Black.Forest.Tools-Tauri.AppImage` |
| Hop today | Electron Settings downloads those URLs when public (no Tauri updater plugin required for hop) |

## Windows Authenticode path (wired)

CI: `.github/workflows/build-tauri.yml` → job `tauri-windows` step **Authenticode sign Setup.exe (org cert)**.

| Condition | Behavior |
| --- | --- |
| `WINDOWS_CERTIFICATE` secret **absent** | Skip sign; publish **unsigned** demo (same posture as Electron CI today). Log says secret absent. |
| Secret **present** | Decode base64 PFX → `signtool sign` + DigiCert timestamp → `signtool verify /pa` on staged Setup.exe before upload. |

Org secrets (names only — never paste values in chat):

- `WINDOWS_CERTIFICATE` — base64 PFX (EV preferred for fewer SmartScreen blocks)
- `WINDOWS_CERTIFICATE_PASSWORD`

Optional later: Azure Trusted Signing instead of PFX; keep the same staged filename.

Smoke after first signed publish: fresh shop PC install must not show unknown-publisher scare.

`tauri.conf.json` `bundle.windows.certificateThumbprint` is optional when CI signs post-build with `signtool` (preferred here so unsigned demo still builds without the cert).

## Tauri updater plugin + minisign

CI (`build-tauri.yml` publish job) always stages `tauri-update.json`. When secret
`TAURI_SIGNING_PRIVATE_KEY` is set **and** `minisign` is on the runner, it also
writes `tauri-update.json.minisig`. Without the secret the manifest stays unsigned
(demo hop still downloads assets by URL).

Generate keypair offline (never commit the private key):

```bash
minisign -G -p tauri-update.pub -s tauri-update.key
# Put tauri-update.key contents in GitHub secret TAURI_SIGNING_PRIVATE_KEY
# Optional password → TAURI_SIGNING_PRIVATE_KEY_PASSWORD
# Paste pubkey into tauri.conf.json plugins.updater.pubkey when enabling the plugin
```

Plugin scaffold (enable after pubkey is in repo/config — not live yet):

```json
"plugins": {
  "updater": {
    "pubkey": "<minisign public key>",
    "endpoints": [
      "https://github.com/BlackForestPorsche/shop-desktop/releases/download/tauri-demo/tauri-update.json"
    ]
  }
}
```

Rollback: prefer-marker delete returns desks to Electron; keep prior assets on tag.

## Linux

AppImage is unsigned-by-default; optional GPG detach-sig for desks that verify. Manjaro crew already trusts org GitHub releases for Electron — match that bar, then tighten.

## Status

| Piece | Status |
| --- | --- |
| Public `tauri-demo` URLs | CI publish on branch push |
| Electron → Tauri hop download | done (code) |
| Authenticode CI path | **done** (skips until org cert secrets) |
| Org EV/OV cert in GitHub secrets | **blocking** (ops) |
| Minisign CI on `tauri-update.json` | **done** (skips until `TAURI_SIGNING_PRIVATE_KEY`) |
| Tauri updater plugin + pubkey in conf | **plan** (enable after pubkey pasted) |
| Rollback via prefer-marker | done |
