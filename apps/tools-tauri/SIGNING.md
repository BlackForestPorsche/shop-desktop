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

## Installer signatures checked by Tools

Electron Tools can refuse to start a downloaded Setup or Tauri installer that the owner did not sign (`src/release-signature.js`). **Off until a public key is set there.** This is separate from Authenticode above: it does not remove the unknown-publisher warning.

Owner steps, in this order:

1. On a private computer, not in this repo: `openssl genpkey -algorithm ED25519 -out release-signing.pem`. Keep that file offline, with a copy in a second safe place. Never commit it or paste it in a chat.
2. In GitHub: Settings, Environments, `release` (create it). Allow only the branch `main` to deploy, then add the environment secret `RELEASE_SIGNING_KEY` with the whole text of `release-signing.pem`.
3. Run both workflows on `main`. Each installer in the releases must now have a `.sig` file next to it.
4. Print the public key: `openssl pkey -in release-signing.pem -pubout -outform DER | base64`. Put that line in `RELEASE_PUBLIC_KEY` in `src/release-signature.js`, remove the marked line in `test/release-signature.test.js`, and release Tools.
5. Test one update on one desk before the others get it.

From then on every installer needs a signature. If the key is lost, desks with this check can only be updated by hand. An older installer that was signed once stays valid. Setup itself still downloads the app from GitHub, and git updates are not covered: the GitHub account needs its own protection (two-factor sign-in, protected `main`).

## Tauri updater plugin + minisign

CI (`build-tauri.yml` publish job) installs `minisign` and always stages
`tauri-update.json`. When secret `TAURI_SIGNING_PRIVATE_KEY` is set, it also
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
