# Black Forest Tools

A desktop window for [shop.blackforestautomotive.com](https://shop.blackforestautomotive.com). It is another way to open the shop tools, on Manjaro, in their own window.

**Shipping product:** this Electron app (`npm start`). A Rust/Tauri cutover demo lives in [`apps/tools-tauri/`](apps/tools-tauri/) — Desk `:8788` + Labels `:8080` + shop WebView — and does not replace Electron until Cap’n signs off full parity (see that folder’s README).

The window loads the live site. The book, the lot, notes, parts, crew, invoices, and the service calendar stay on the site. Publishing the site updates this window. This project does not keep a copy of the shop, and it does not need a new API.

## Install on Manjaro

```bash
sudo pacman -S nodejs npm git
cd ~
git clone https://github.com/BlackForestPorsche/shop-desktop.git
cd ~/shop-desktop
npm install
npm run install-menu
```

`install-menu` also arms **start at login** (systemd --user + XDG). Shop desks want that on. Skip with `npm run install-menu -- --no-autostart`. Turn it off later with `npm run disable-autostart` (or `bash scripts/disable-tools-autostart.sh`).

If zsh asks `correct 'npm' to 'nm'?`, answer `n`. After `pacman` finishes, open a new terminal so `npm` is on your PATH.

Open **Black Forest Tools** from the application menu, or run `blackforest-tools`.

If the window opens and closes right away, the Electron binary may not have downloaded. Fix it from a terminal:

```bash
cd ~/shop-desktop
bash scripts/ensure-electron.sh
npm start
```

`~/.local/bin` needs to be on `PATH` for the command. The menu entry does not depend on that. A new login picks up the path on Manjaro. Launch errors are written to `~/.local/state/blackforest-tools/launch.log`.

To run it without installing the menu entry:

```bash
cd ~/shop-desktop
npm start
```

## What stays in sync

- Shop records come from the site as you use them, including `/_serverFn/`, `/api/google/start`, and `/api/shop-archive`.
- The first document load skips the HTTP cache, and the window asks to reload when a publish changes the site's scripts.
- **Shop → Reload and pick up site updates** (Ctrl+Shift+R) forces that immediately.
- This computer remembers the unlock, theme, and offline write queue for this window. That saved session lives in `~/.config/Black Forest Tools`. A browser on the same machine has its own. After you unlock here, you are on the same shop data.

Parts-catalog links open in the normal browser. Google sign-in stays in this window so Connect Google can finish back on the shop server.

## Shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+R | Reload |
| Ctrl+Shift+R | Reload and pick up site updates |
| Alt+Left / Alt+Right | Back / forward |
| Alt+Home | Shop home |
| Ctrl+Q | Quit |

## Menus

The window keeps a normal Electron menu bar: **Shop**, **Labels**, **Settings**, **Edit**, **View**, **Help**.

- **Shop** — home, back/forward, reload, site-update check, quit
- **Labels** — thin service controls only: **Labels service status…** / **Restart Labels service** (also under Settings). Not a second Labels app; print buttons live on the shop site.
- **Settings → Check for updates** — desktop app updater (git pull in place on Manjaro and Windows Setup; Portable download only when there is no shop-desktop git checkout)
- **Settings → Apply shop look…** — explicit one-shot retrofit for Black Forest–owned desks (printer pointers, Tools login autostart, Desk policy checklist). Does **not** change wallpapers (desktop or Roadster slideshow). Confirms before changing anything. Boot logo / Plymouth out of scope. Same steps from the terminal: `npm run apply-shop-look` (or `scripts/apply-shop-look.ps1` / `scripts/apply-shop-look.sh`).
- **Help → About** — version info; About dialog also offers **Check for updates**

There is no in-page **Check for updates** button next to the avatar/header.

## Shop PC look (owned desks)

For coworker / Cap’n shop PCs that should match the Black Forest desk standard — **not** a silent policy push:

1. Install Tools with **Setup** (Windows) or `install-linux-desk.sh` (Manjaro).
2. Open Tools → **Settings → Apply shop look…** and confirm, **or** run the one-shot script from the checkout.
3. Install Desk yourself from the pointers file the wizard writes (Firefox Hub signed XPI, or Chrome/Edge unpacked zip). The wizard does not force-install extensions.

Windows nudges the office default printer toward **HP9130e** (never DYMO), enables Tools login autostart, and writes Desk pointers. Linux (A8) checks HP9130e, enables autostart, and leaves Plymouth alone. Neither platform changes wallpapers or the Roadster slideshow.


## Labels service (LabelWriter 550)

From **1.5.9**, Black Forest Tools **owns the Labels print service** (no day-to-day separate Labels desktop app):

- Vendored under [`labels/`](labels/) (synced from [label-connect](https://github.com/BlackForestPorsche/label-connect)).
- On Tools start: probe `127.0.0.1:8080`; if empty, spawn `node labels/server.mjs` (system Node, CUPS / Windows PrintTo unchanged). **Adopts** an already-running server (e.g. Manjaro `labels.service`) only when it proves that it knows this user's `desk-bridge-secret` (`GET /api/prove?nonce=…`). An older Labels that cannot prove that secret is replaced when Tools started it, or left alone with a port-conflict message for any other program. Tools does not print through a listener that fails the proof.
- Manjaro install (`install-manjaro.sh` / `install-labels-service.sh`) points **systemd --user `labels.service`** at the vendored `labels/server.mjs` so reboot does not bring back a stale `~/label-connect` on `:8080`.
- Desk Create RO still posts `POST /api/print-ro` to localhost. That call now needs the local Labels secret, and Desk must first prove Labels on the port. An older Desk stops printing Create RO until it is updated. Shop Print from this Electron window still works: Tools attaches the secret for the shop page. Shop Print from the Tauri shop window still works: the page fetch wrapper attaches the local secret.
- Print / settings **buttons** belong on the shop site — Tools does not embed Labels UI chrome.
- Thin menu: **Labels → status / restart** only.
- Not mixed into the pirate idle overlay.

```bash
npm run ensure-labels
bash scripts/install-labels-service.sh
npm run sync-labels -- ~/label-connect
```

## Update the window itself

Shop publishes do not require an update of this project — the window reloads the live site.

**Desktop-app** changes (menus, shortcuts, offline page, this updater) come from this repo:

- **Manjaro and Windows Setup (git install):** the app checks GitHub on a schedule and can **Update and restart** for you (`git pull` + `npm install`) in place — never a Portable download for routine updates.
- **Check for updates:** **Settings → Check for updates** (or **Help → About → Check for updates**). Same updater path. If a `%USERPROFILE%\shop-desktop` / `~/shop-desktop` checkout with an `origin` remote exists, that wins even when the running binary is a leftover Portable.
- **Windows portable (bootstrap only):** only when there is no usable shop-desktop git checkout does Check for updates offer the latest Portable `.exe` from GitHub Releases.

## Pirate idle overlay

After **5 minutes** with no mouse, keyboard, scroll, or touch activity in this window, a small pirate fleet starts sailing over the shop UI (Electron shell only — the hosted site is unchanged). Every additional 5 minutes of idle adds one more ship (capped). Each new ship lottery-picks one of four looks (pixel arcade, desk silhouette with brand blue, ink cartoon, night harbor neon). The sea is the **whole window**. Ships **sail** across it, trade cannon fire, can **ram and sink** each other, and respawn toward the idle target so the fight stays alive. **Click on empty water** dismisses the overlay (mousemove / hover / keys do not). Soft activity still resets the idle clock while the overlay is off. The idle clock keeps running while the window is visible (including unfocused / second monitor). While the pirate overlay is showing, Windows Page Visibility flaps (occlusion / multi-monitor) do not pause it. For QA, launch with `BF_IDLE_MS=10000` to use a 10s interval (production default stays 5 minutes).

**Toggle (from 1.5.45):** **Settings → Pirate idle overlay** (checkbox, default **on**) turns the automatic idle fleet off on weaker PCs. The preference is saved in the Tools user-data folder (`pirate-idle-overlay.json`). **Settings → Launch pirate game** still starts combat when idle is off.

### Pirate combat (optional, from 1.5.17; Settings launch from 1.5.18)

Idle-only people get the screensaver above, forever: no prompts, no HUD, no pressure to play. Combat is opt-in.

- **Start from Settings (from 1.5.18):** **Settings → Launch pirate game** opens the overlay immediately and takes the helm of a flagship — no 5-minute idle wait. It is a menu item only (no header button); if nobody uses it, idle behavior is unchanged. From **1.5.22**, a failed launch shows a dialog and writes `pirate:` lines to `%LOCALAPPDATA%\blackforest-tools\tools.log`. From **1.5.25**, Launch prefers the **in-page overlay on the shop window** (same as idle); if that is clipped or invisible, Tools attaches a **same-window shell overlay** (WebContentsView). A separate Pirate window is last resort only. From **1.5.45**, Launch still works when **Pirate idle overlay** is unchecked.
- **Start from the screensaver:** click one of the sailing ships (hover shows a small "Take the helm" tag). That ship becomes your flagship (brand-blue ring and pennant); the other ships on screen turn hostile. Clicking empty water still dismisses the whole overlay.
- **Sail (from 1.5.33):** **W** sails up, **S** down, **A** left, and **D** right on the screen (arrows match). The bow points that way at once. There is no yaw. The sea is still the whole window.
- **Fire:** **click** (or hold) to land a cannonball where you click; clicking near an enemy leads the shot. **Space** fires at the nearest ship. Enemy shots show a red landing ring so you can sail out of the way. Fog hides a lead if you are outside the bank.
- **Waves (from 1.5.27, wider from 1.5.30):** a horde, not a skirmish. Each wave sends more hulls, faster, and tougher (sloops, then brigs, galleons, raiders, frigates, fireships that ram and burst, privateers, prize ships that run, wraiths that phase). Several can be on the sea at once. Sunk ships chain a combo (up to x4) and pay **doubloons**. Some drop repair barrels; galleons, bosses, and prize ships drop chests. Between waves pick one of three refits (hull, reload, heavy shot, speed, twin guns, repair).
- **Sea events (1.5.30):** separate from the hull plan — fog banks, squalls, telegraphed broadsides, a kraken arm, supply crates, and boarding parties. Bosses open with one of those (broadside, fog, or squall).
- **Sound (1.5.31):** once you take the helm, a quiet music bed plays under cannon fire, hits, sinks, blasts, refits, and commissioning a bigger ship. The screensaver stays silent. **Sound** on the helm mutes the fight and remembers that choice on this desk.
- **Helm and sea (1.5.32):** the flagship gets way on faster and the keel holds the line, so a turn does not slide the old way. **A** still turns the nose left and **D** right while you sail ahead. Combat water is a darker sea, with a bow mark, thicker hull pips, and brighter shot trails so a fight reads at a glance. The screensaver stays a light wash over the shop.
- **Screen sail (1.5.33):** the helm no longer turns. **W** sails up, **S** down, **A** left, and **D** right on the screen, and the bow points that way at once. Idle ships change course onto one of those four directions instead of swinging through a turn.
- **Helm fixes (1.5.34):** **Yard** has its own place under **Stand down** (the two buttons used to sit on top of each other, so Yard could not be clicked). A flagship launched from Settings starts in open water instead of under the helm readout. The hull readout keeps its real size after a wreck.
- **Bosses:** every 5th wave a big hull arrives — Man-o'-war, then Black Galleon, then Dreadnought — with a health bar and a broadside. At half hull it spills escorts.
- **Hazards:** the sea rolls sinkholes (pull and chew hulls), megalodons (cross the window and bite), reefs, and drift mines. They hit everyone. Sail around them.
- **Yard:** **Yard** spends doubloons on permanent hull, sails, powder, shot, and range, plus trim, sails, pennants, wakes, and figureheads. Those stay on this desk (`localStorage`), not on an account.
- **Bigger ship:** on the wreck screen, **Commission** spends that run's score (it is not posted and does not raise the best) to move to a brig, then a frigate, a galleon, and a ship of the line, each with better base stats. Idle ships stay the screensaver.
- **Leave:** **Esc** / **Stand down** returns to the screensaver (the fleet stays afloat). If you are sunk, **Sail again** or **Back to the sea**. Clicking empty water still dismisses idle ships.
- **Progress:** this computer still keeps a personal best in `localStorage` key `bf-tools-pirate-v1`. The shop boards are separate. A kept run posts to the shop for the **signed-in desk person** (the widget session — Logan's score updates only while Logan is signed in). No new account and no pasted key. The shop keeps the best score for **today**, **this week**, **this month**, and **this Tools revision** (the app version; a new version starts a new revision board). **Settings → Pirate leaderboard** shows all four. The death screen shows the same four beside each other. If the shop has not published that route, the death screen still shows those four from this desk and says the shared board is not published. A desk that is signed out does not get a made-up ranking.
- Flavor only: ship names and pennants use fictional names and tiny generic pixel car silhouettes (coupe, SUV, wedge, sedan). No official badges or logos. Labels / DYMO printing is untouched.

Code: `src/idle-fleet.js` (idle fleet rules), `src/idle-combat.js` (combat rules, pure), `src/idle-fx.js` (particles), `src/idle-art.js` (canvas drawing), `src/pirate-audio.js` (combat bed and cues), `src/shell-chrome.js` (overlay, HUD, input).

Manual update on Manjaro still works:

```bash
cd ~/shop-desktop
git pull
npm install
```

## Windows

**Setup is the Windows desk.** It is a git checkout of this repo at `%USERPROFILE%\shop-desktop` — the same shape as the Manjaro install — so it behaves like Linux: git auto-update, login autostart, Tools-owned Labels, shared widget session.

Run `scripts\bootstrap-windows.ps1` (or the compiled `Black.Forest.Tools-Setup.exe`, built by `npm run setup-windows`). It needs Node on PATH (tries `winget` when missing). Git is optional — when git is missing or fetch fails, Setup downloads the main-branch zip and installs that. Then:

- clones / fast-forwards the checkout and runs `npm install` (this also installs the Labels print server dependencies);
- creates Start Menu + Desktop shortcuts for **Black Forest Tools** and **Black Forest Shop Widget**. They run `scripts\launch-tools.vbs` / `launch-widget.vbs` (no npm window), which start `electron.exe .` so Windows never opens the bare Electron welcome page; `--widget` selects the widget process through `src/entry.js`;
- registers the `BlackForestShopDesktopUpdate` scheduled task (every 30 minutes, hidden) that fast-forwards `main`, plus Shop → Check for desktop updates inside the app;
- turns on **start at login** (Startup folder + `HKCU\...\Run`). Opt out with `install-windows.ps1 -NoAutostart` or `scripts\disable-tools-autostart.ps1`.

What Tools does on Windows, matching Manjaro:

- **Login / lock bridge:** the shared session lives in `%LOCALAPPDATA%\blackforest-tools\` (`widget-session.json`, `lock-latch.json`; Linux uses `$XDG_DATA_HOME/blackforest-tools`). Desk imports it from Tools' loopback bridge on `http://127.0.0.1:8788` (also `::1` on Linux, because `localhost` is IPv6-first there). `GET /v1/widget-session`, lock, follow, session publish, and session delete require the machine-local `desk-bridge-secret`, including calls from the installed Desk extension. Desk first asks `GET /v1/hello?nonce=…` and Tools proves that it knows the secret; Desk then signs each request (`X-Blackforest-Bridge-Auth`) and checks the signed reply, so the secret itself is not sent (`src/bridge-proof.js`, `bridge_proof.rs`). `REQUIRE_PROOF` is on: the raw secret is refused, and `/health` names the signed-in person only after Desk proves it knows the secret. An older Desk must be updated. Tools creates that file on start next to `widget-session.json` (mode `0600`) and registers the native-messaging host Desk uses to read it. CORS still allows the shop origin and the installed Desk origin only. Desk is recognised by its store id or its standard folder (`%LOCALAPPDATA%\BlackForest\Desk-chromium` or `~/label-connect/extension/chromium`). A matching extension name is not enough. For a Desk loaded from another folder, put its id from `chrome://extensions` on its own line in `desk-extension-ids.txt` next to `widget-session.json`, then restart Tools. A non-loopback `Host` header is rejected. Labels only listens on this computer: a network address in `LABELS_HOST` is ignored. Print, label save, saved labels, and Desk updates need the local secret as well as a shop Origin, the local Labels editor Origin, or a pinned Desk Origin. Tools adopts a Labels server only when it proves that secret. Gate / lock never goes through Labels `:8080`. A shop sign-in in either window is the same person: Tools mints the Bearer with `POST /api/widget/session/from-gate` and writes `bf_shop_gate` back as SameSite=None. Writes retry on `EPERM`/`EBUSY` so a widget reading the file does not break a save.
- **Labels (Create RO print):** Electron Tools starts the vendored `labels/` server on `127.0.0.1:8080` (or adopts one already running). It uses system Node, or falls back to Electron-as-Node when the desk has none. The Tauri beta starts native Labels on that port, or falls back to the vendored `labels/` server when native Labels cannot start. Either path adopts a listener already on the port only when `GET /api/prove?nonce=` proves the local secret. Print history is kept in `%LOCALAPPDATA%\blackforest-tools\labels`. Printing goes through Windows.Data.Pdf + `PrintDocument` to the LabelWriter/DYMO queue, then SumatraPDF, then shell `PrintTo` (details in label-connect's README; override with `LABELS_PRINTER`, `LABELS_WIN_ROTATE`, `LABELS_WIN_DPI`, `LABELS_WIN_PRINT`, `LABELS_SUMATRA`). Shop Print from this Electron window still works: Tools attaches the secret for the shop page. Shop Print from the Tauri shop window still works because the page fetch wrapper attaches the local secret.
- **Shop Widget:** `npm run widget` / the Shop Widget shortcut (lot, book-today, notes) shares the same session file.
- **Open in Firefox signed in:** uses `firefox.exe` from Program Files when installed, otherwise the default browser.
- **Crash log / reports (1.5.20):** Tools writes `%LOCALAPPDATA%\blackforest-tools\tools.log` (rotates to `tools.log.1`; Help → Open logs folder) and Crashpad minidumps to `%LOCALAPPDATA%\blackforest-tools\crashes\`. Uncaught errors, rejected promises, dead renderers and GPU process exits are logged instead of ending the app; a dead renderer reloads (3 per 2 minutes, then the offline page). If the GPU process fails twice in 10 minutes Tools relaunches once with hardware acceleration off (`gpu-fallback.json` in the same folder; delete it to retry). Force it with `BF_TOOLS_DISABLE_GPU=1` / `--bf-disable-gpu`, or ignore the saved fallback with `BF_TOOLS_ENABLE_GPU=1`. Labels failures, the Desk bridge and the pirate screensaver are isolated: each logs and stays off rather than closing the window. Labels' own output is in `labels-server.log` beside it.
- **Windows flicker (1.5.21):** Tools disables Chromium `CalculateNativeWinOcclusion` (same switch Shop Widget already used) so partial cover / taskbar peek does not stop and restart painting. The pirate idle overlay also caps ambient redraw at 30fps and promotes its layer so translucent canvas compositing is less likely to tear.
- **Pirate launch on Windows (1.5.22–1.5.25):** Settings → Launch pirate recovers from a prior canvas fault, ignores `document.hidden` flaps while the overlay is up, and logs `pirate: menu-click` / `pirate: launch-requested` / `pirate: launch-ok` / `pirate: launch-aborted <reason>` to `tools.log` (via `console.log`/`warn`, which are always teed). Default is the in-page overlay on the shop window; a same-window shell overlay is used if the page clips it; a separate BrowserWindow is last resort. A true failure of all paths shows a dialog.
- **Check for updates (1.5.33):** Settings → Check for updates still reports a newer published Windows release when git itself cannot fetch (a saved GitHub token that GitHub now rejects, or a checkout owned by another user after Setup was allowed to elevate). The 30-minute task uses the same git flags. If that task already pulled, Check for updates asks to restart instead of calling the running window current.

- **Updating (1.5.34):** **Update and restart** no longer freezes the window while it downloads. A small "Updating Black Forest Tools" notice shows until the restart, and packages are reinstalled only when the update changed them, so most updates take seconds.
- **Labels restart (1.5.34):** Tools leaves the Labels service running when it quits so labels still print. **Labels → Restart Labels service** now really restarts that service, and Tools restarts it by itself after an update so the new Labels code is the one printing. A Labels service started by another program is left alone, and the dialog says so.
- **Shop Widget (1.5.34):** locking or unlocking in Tools or another widget window shows in every widget within a few seconds. The unlock list matches the shop unlock screen (Sue added, John removed), and **Someone else…** lets a person added on the site later unlock by typing their name.
- **Plain words (1.5.35):** every dialog (updates, About, Labels, Firefox, pirate game) says what happened and what to do next, without git or folder names. The update prompt lists what is new. **Settings → Pirate leaderboard** shows the scores on this computer while the shop site has no shared board.
- **Slow start and offline (1.5.35):** when the shop site cannot be reached at login, an "Opening Black Forest Tools" notice shows while Tools waits (never on a normal start), and the offline page tries the shop again by itself every 20 seconds and as soon as the network is back.
- **Labels CORS (1.5.37):** the shop Labels page may print, load QR codes, and save layouts through the desk LabelWriter service (shop origin only). Create RO dry-run status stays as before; real Create RO print is still Desk.
- **Labels Print (1.5.43):** Tools replaces a foreign/stale Labels process on `:8080` when shop Print CORS is missing (legacy `label-connect` left GET status working while POST failed). The shop window also grants Chromium `loopback-network` so Print to `127.0.0.1:8080` is not denied by the session permission handler.
- **Create RO CORS (1.5.44):** Desk `chrome-extension://` / `moz-extension://` Origins may `POST /api/print-ro` again. Tools 1.5.42 hardened non-shop POST to `origin_not_allowed`, which blocked Create RO after the vendored Labels server owned `:8080`. Shop live print-ro stays dry-run-only.
- **Pirate idle toggle (1.5.45):** **Settings → Pirate idle overlay** (default on) turns off automatic idle ships on weaker PCs. Preference is saved on the desk. **Launch pirate game** still starts combat when idle is off.
- **Labels CUPS queue (1.5.46):** Linux Labels finds the LabelWriter even when CUPS renamed it (`LabelWriter-550` instead of `LabelWriter550`) and always prints with `lp -d <that queue>` — it never changes the OS default printer (shop HP / HP9130e stays default). Only a printer on USB is found by itself. For a shared or network DYMO, or when more than one is installed, set `LABELS_PRINTER` to the exact queue name.
- **Labels service (1.5.47):** Manjaro `labels.service` is rewritten to the vendored Labels tree on install/update, so boot no longer starts legacy `~/label-connect` (wrong CUPS queue name + Desk/shop CORS 403). Tools also `systemctl --user stop labels.service` before replacing a stale `:8080` owner.
- **Windows Create RO Labels (1.5.48):** Tools finds Labels on Windows by `labels/server.mjs` / `label-connect/server.mjs` in the command line — not only `node.exe` — so Electron-as-Node Labels on Setup desks (no system Node) can be restarted and replaced when shop Print CORS is stale. Restart uses `taskkill`. Print still targets LabelWriter/DYMO only; **HP9130e stays the OS default**.
- **Shop look wizard (1.5.49):** **Settings → Apply shop look…** (and `npm run apply-shop-look`) is an explicit one-shot for owned desks: brand wallpaper, HP9130e printer pointers, Tools login autostart, Desk install checklist. Boot logo / Plymouth out of scope; no new always-on services.
- **Shop look no wallpaper (1.5.50):** Cap’n correction — Apply shop look no longer changes desktop wallpaper or the Roadster slideshow. Printers (HP9130e default, never DYMO), Tools autostart, and Desk policy pointers remain.
- **Setup-only update (1.5.54):** `Black.Forest.Tools-Setup.exe` updates Tools without git — git when it works, otherwise the main-branch zip. Windows CI drafts the release until Setup + Remove-Reinstall are both on the tag, then publishes as latest (stops Downloads 404 mid-upload). Stable Portable / Packaged names are staged beside versioned builds.
- **Start Menu search (1.5.55):** Start Menu / Desktop / Startup shortcuts target `wscript.exe` with the VBS launcher args (not a bare `.vbs` TargetPath). Windows Start search often skipped script-target shortcuts after Remove/reinstall. Setup also warns when run elevated (wrong profile) and verifies the Start Menu `.lnk` exists. **Check for updates → Update and restart** (git) and the 30-minute task both re-run `install-windows.ps1 -NoAutostart` so shortcuts stay searchable; Setup / release update already did.
- **Start names + launch (1.5.56):** Start Menu / Desktop shortcuts target `electron.exe` with an absolute checkout path (Windows search also skips `wscript.exe` hosts). Exact names: **Black Forest Tools**, **Black Forest Shop Widget**, folder **Black Forest Automotive**. Setup prints those names, opens the Start Menu folder in Explorer, and launches Tools (VBS → electron fallback) before “Press Enter”.
- **Setup after zip (1.5.57):** Cap’n saw Expand-Archive progress finish then Setup close with no Tools. Root cause: errors after the zip step closed the console immediately (no pause), and UTF-8-without-BOM + non-ASCII dashes could break Windows PowerShell 5.1. Setup now uses ASCII-only bootstrap, writes the temp script with UTF-8 BOM, silences zip progress bars, runs npm via cmd with electron.exe check, traps failures with “Press Enter”, then shortcuts + launch.
- **Setup unlocks Labels (1.5.58):** Labels runs as part of Tools. Replacing `shop-desktop` while Labels holds `labels/` failed with “used by another process.” Setup (and Remove/uninstall) now stop Tools + Labels processes before touching that folder.
- **Update unlock + taskbar pin (1.5.59):** Windows Update no longer runs `npm install` while Tools holds `electron.exe` (deferred to `launch-tools.vbs`, same idea as Linux). Update also stops orphan Labels before git. Shortcuts stamp AppUserModelID so taskbar Pin keeps the app path (not bare Electron welcome).
- **Hard-kill before install (1.5.60):** Setup, Remove/reinstall, and Update `taskkill /F /T` every `electron`/`node` under `shop-desktop` (plus Labels) before zip/npm/replace — no Task Manager step for desks.
- **Pirate Survivors depth (1.5.53):** Richer idle/combat sea (horizon islands, lighthouse blink, ghost sails, seabirds, stars) on the shared water path; clearer pixel/silhouette/ink/neon hulls + pulsing flagship ring; Deck mortar → Bombard lob-splash weapon; manta-ray sea monsters in mid waves; mortar landing telegraph. Soft/Hard still skips scenery under mem pressure. Idle overlay (5‑min, click-water dismiss) and Settings → Launch pirate unchanged. Shop WebView and Labels untouched. Classic combat: `archive/pirate-classic/` (tip `4c1c06c`).
- **Pirate Survivors (1.5.52):** App-store polish on the 1.5.51 survivors loop — sea-monster silhouettes + richer shared water/gem/weapon FX (idle ambient uses the same art), tighter XP/magnet/vacuum, level-up dim + evolve cards, weapon/passive HUD strip, gem/level-up/evolve/aura audio, hit-stop juice, Soft/A8 perf budget (alive/projectile/gem/trail + combat FPS cap). Idle overlay (5‑min, click-water dismiss) unchanged. Shop WebView and Labels untouched. Classic combat: `archive/pirate-classic/` (tip `4c1c06c`).
- **Look (1.5.36):** the Yard says what each refit does, what it costs, and how far it is fitted; the wreck screen hides the helm readout behind it and scrolls as one page; ships already on the sea hold fire for 2.5 seconds when you take the helm. The Shop Widget has named buttons (Refresh, Tools, Lock), names with capitals, a "Loading…" state, its own words for an empty lot, book, or notes, and an unlock form that fits the window.
- **Follow AllData (1.5.37):** **Settings → Follow AllData R/O** (off by default). When on, Desk posting an RO to Tools on `127.0.0.1:8788/v1/follow` opens that job on the shop site at `/job?ro=…` (optional `tab`). Labels still print if Follow fails.
- **Follow no-flash (1.5.38):** repeated `/v1/follow` pings for the same RO and tab no longer reload `/job` — only a new RO or tab change navigates.
- **Follow silent (1.5.39):** Follow navigation no longer raises the Tools window or flashes the taskbar — background `loadURL` only.

**Portable (secondary):** GitHub Actions also builds a portable `.exe`. It is only a bootstrap for a machine that cannot run Setup yet — it has no git auto-update, no login autostart and no widget shortcut. Do not treat it as the day-to-day desk; run Setup.

To build the Windows packages yourself (on Windows):

```bash
npm install
npm run dist:win        # NSIS + Portable, labels/ shipped under resources/
npm run setup-windows   # dist/Black.Forest.Tools-Setup.exe (git or zip Setup)
```

Outputs land in `dist/`.

## AppImage (Linux)

`npm run dist` builds a Linux AppImage with electron-builder. On Manjaro, an AppImage needs `fuse2`:

```bash
sudo pacman -S fuse2
```

The Manjaro source install above is the straightforward Linux setup.

## Shared login (Tools ↔ Plasma ↔ Firefox ↔ Desk)

One desk unlock covers Plasma widgets, Black Forest Tools, Firefox on the shop site, and the Black Forest Desk extension.

1. Unlock **Black Forest Tools** or a Plasma shop widget (person + PIN).
2. Tools writes `~/.local/share/blackforest-tools/widget-session.json` and, while running, serves the Bearer on loopback `http://127.0.0.1:8788/v1/widget-session` for Desk. Desk reads `desk-bridge-secret` through the native-messaging host, asks `GET /v1/hello?nonce=…`, and signs each later call (`X-Blackforest-Bridge-Auth`). The raw secret is refused. A Desk extension Origin without that proof is rejected. The Plasma widget and Shop Widget still read the session file and do not call this endpoint. Current desks need the Desk update that uses the proof before this Tools build is installed.
3. If Tools still has a shop gate cookie but the session file is missing/expired (window looks unlocked, Desk said “no shared session”), Tools **1.5.4+** re-mints the Bearer via `POST /api/widget/session/from-gate` on launch and after unlock.
4. Tools **1.5.5+** always `POST /api/widget/session/exchange` after unlock (and when a shared Bearer appears) so the Tools window SPA gets `bf_shop_gate` in the Electron jar — even when TanStack unlock Set-Cookie does not stick.
5. **Shop → Open in Firefox signed in** (or `npm run firefox-signed-in` / `blackforest-firefox-signed-in`) mints a one-time shop handoff URL and opens it in your **default** Firefox profile (`firefox --new-tab` — never a new profile).
6. Desk popup **Use Tools session** (or auto-import on open) pulls that Bearer — no PIN retype when Tools is already unlocked.

Requires shop site beta **0.1.25+** for `/api/widget/session/exchange` and `/api/widget/session/handoff`, and **0.1.34+** for `/api/widget/session/from-gate`.

## KDE Plasma widget (Manjaro)

Live shop views on the desktop or a panel. Uses the shop widget API (`/api/widget/…`, beta). Unlock once with your person + PIN; every widget instance on that computer shares the session.

- **On the Lot** and **Book — today** stay read-only.
- **My open notes** lists notes (`GET /api/widget/views/notes`) and, for desk/bot unlocks, can leave a note for a desk person (`POST /api/widget/notes`, shop beta 0.1.18+). Author comes from the session; pick a recipient, write the text, send.

Requires **Plasma 6** (Manjaro KDE current).

```bash
cd ~/shop-desktop
git pull
npm run install-plasma
```

That installs:

- the plasmoid to `~/.local/share/plasma/plasmoids/com.blackforestautomotive.shop`
- `blackforest-widget-session` to `~/.local/bin` (keeps the token file mode `0600`)
- `~/.local/share/blackforest-tools` at mode `700`
- a **30-minute** user systemd timer (`blackforest-shop-widget-update.timer`) that fast-forwards this git checkout and reinstalls the plasmoid when `main` moves — same idea as Pro Circuit. Lot and notes copies pick up new QML after that reinstall (plasmashell restarts when HEAD changed).

Then:

1. Right-click the desktop or a panel → **Add Widgets…**
2. Search for **Black Forest Shop** and add it (add more than once for multiple views)
3. Open the widget, unlock with your shop person and PIN
4. Configure each copy: right-click the widget → **Configure…** → pick **On the Lot**, **Book — today**, or **My open notes**, and the refresh interval

Lock from any instance clears the shared session for all copies. PIN and token are not logged. Notes creates use the same Bearer session; viewers can read notes but cannot create.

If the widget does not show up after install, log out of Plasma once, or run `plasmashell --replace &`. `~/.local/bin` must be on `PATH` so the widget can call the session helper.

Manual widget refresh (same as the timer):

```bash
cd ~/shop-desktop
bash scripts/update-plasma-widget.sh
```
