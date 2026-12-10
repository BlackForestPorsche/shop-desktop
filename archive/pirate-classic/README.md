# Classic pirate combat snapshot (pre–Survivors)

Frozen copies of desk pirate combat **before** Tools 1.5.51 Vampire Survivors remake.

| Item | Value |
| --- | --- |
| Classic tip | `4c1c06cebaaacdef4beaf90026aff9ed28887d45` (`main` / #93) |
| Survivors land | Tools **1.5.51** / PR #94 |
| Live path | `src/shell-chrome.js` + `src/idle-combat.js` (+ `src/idle-survivors.js`) |

These files are **not loaded at runtime**. They exist so Cap’n can roll back **combat** without archaeology.

**Idle overlay** (5‑minute screensaver, ambient fleet, click-water dismiss) keeps that behavior and draws through the **live** `src/idle-art.js` / `src/shell-chrome.js` path — never this archive. If Survivors (or later) upgrades ship/sea art, ambient uses those live assets automatically.

## Restore classic combat (git)

From a shop-desktop checkout:

```bash
git checkout 4c1c06cebaaacdef4beaf90026aff9ed28887d45 -- \
  src/idle-combat.js \
  src/shell-chrome.js \
  src/idle-art.js
# remove survivors module if present
git rm -f src/idle-survivors.js test/idle-survivors.test.js 2>/dev/null || true
# bump package.json version / tests as needed, then commit
```

Or copy from this archive:

```bash
cp archive/pirate-classic/idle-combat.js src/idle-combat.js
cp archive/pirate-classic/shell-chrome.js src/shell-chrome.js
cp archive/pirate-classic/idle-art.js src/idle-art.js
rm -f src/idle-survivors.js
```

Ambient **idle overlay** (5‑minute spawn, click-water dismiss only) lived in the same `shell-chrome.js` / `idle-fleet.js` and was not the combat remake — prefer restoring only the three files above, keep current idle-fleet prefs.

## What classic felt like

- Click / Space to fire cannons; wave-clear **refit** draft (not XP level-ups)
- No auto-weapons / XP gems / evolutions / sea-monster wave mix
- Same yard, boards `{ score, wave, sunk }`, Settings → Launch pirate
