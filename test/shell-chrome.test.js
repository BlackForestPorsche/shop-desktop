"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("shell chrome source does not inject a Check for updates header button", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.equal(/Check for updates/.test(source), false);
  assert.equal(/class="bar"/.test(source), false);
  assert.equal(/part="updates"/.test(source), false);
  assert.match(source, /Pirate idle overlay/);
});

test("shell chrome idle clock does not require window focus", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.equal(/windowFocused/.test(source), false);
  for (const m of source.matchAll(/addEventListener\("blur", (\w+)\)/g)) {
    assert.equal(m[1], "clearHeldInput");
  }
  assert.match(source, /function idleRunning\(\)/);
  assert.match(source, /if \(overlay\.classList\.contains\("on"\)\) return true;/);
  assert.match(source, /return appActive;/);
});

test("idle overlay dismisses on click only — not mousemove or hover", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.match(source, /function onSoftActivity/);
  assert.match(source, /function onDismissClick/);
  assert.match(source, /if \(fleet\.length\) return;/);
  assert.match(source, /Click to return to the shop/);
  assert.match(source, /"mousemove"/);
  assert.match(source, /"pointermove"/);
  assert.match(source, /dismissEvents = \["click", "auxclick"\]/);
  assert.match(source, /overlay\.addEventListener\(name, onOverlayClick\)/);
  assert.equal(/function onActivity\(\)/.test(source), false);
  assert.equal(/Move the mouse or press a key/.test(source), false);
});

test("idle overlay sails, sinks, and respawns toward the idle target", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.match(source, /stepShipSail/);
  assert.match(source, /applyCannonHit/);
  assert.match(source, /shipsCollide/);
  assert.match(source, /stepShipSink/);
  assert.match(source, /syncFleet\(\)/);
});

test("Soft mem pressure throttles ambient FPS and fleet cap", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.match(source, /function setMemPressure/);
  assert.match(source, /function ambientFrameMs/);
  assert.match(source, /function playFrameMs/);
  assert.match(source, /function effectiveMaxShips/);
  assert.match(source, /memPressure === "soft"/);
  assert.match(source, /1000 \/ 15/);
  assert.match(source, /raw === "soft" \|\| raw === "warn"/);
  assert.match(source, /const softFx = memPressure === "soft" \|\| memPressure === "hard"/);
});

test("preload wires BF_IDLE_MS into mountShellChrome", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "preload.js"), "utf8");
  assert.match(source, /resolveIdleIntervalMs/);
  assert.match(source, /BF_IDLE_MS/);
  assert.match(source, /idleIntervalMs:/);
});

test("combat is opt-in: ambient idle shows no play UI and a ship click takes the helm", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.match(source, /HINT_AMBIENT = "Click to return to the shop"/);
  assert.match(source, /<div class="hud" hidden>/);
  assert.match(source, /<div class="cards cond" hidden>/);
  assert.match(source, /<div class="wreck" hidden>/);
  assert.equal(/Play|Start game|Join the fight/i.test(HINT_FROM(source, "HINT_AMBIENT")), false);
  assert.match(source, /const ship = e\.type === "click" && e\.button === 0 \? shipAt/);
  assert.match(source, /takeCommand\(ship\)/);
  assert.match(source, /if \(mode === "play"\) return;/);
  assert.match(source, /overlay\.addEventListener\("pointerdown", onOverlayPointerDown\)/);
  assert.match(source, /mode !== "ambient"\) return;/);
});

test("combat leaves Labels and the DYMO print path alone", () => {
  for (const file of ["shell-chrome.js", "idle-combat.js", "idle-fx.js", "idle-art.js"]) {
    const source = fs.readFileSync(path.join(__dirname, "..", "src", file), "utf8");
    assert.equal(/dymo|labels-server|label-connect/i.test(source), false, file);
  }
});

function HINT_FROM(source, name) {
  const m = new RegExp(`${name} = "([^"]*)"`).exec(source);
  return m ? m[1] : "";
}

test("idle overlay caps ambient FPS and promotes its compositor layer", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.match(source, /function ambientFrameMs\(\)/);
  assert.match(source, /return 1000 \/ 30/);
  assert.match(source, /const budget = mode === "ambient" \? ambientFrameMs\(\) : playFrameMs\(\)/);
  assert.match(source, /budget && lastFrame && t - lastFrame < budget/);
  assert.match(source, /transform: translateZ\(0\)/);
  assert.match(source, /backface-visibility: hidden/);
});

test("Settings launch starts combat through preload IPC without changing idle rules", () => {
  const chrome = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  const preload = fs.readFileSync(path.join(__dirname, "..", "src", "preload.js"), "utf8");
  const main = fs.readFileSync(path.join(__dirname, "..", "src", "main.js"), "utf8");
  assert.match(chrome, /function launchGame\(\)/);
  assert.match(chrome, /takeCommand\(flagship\)/);
  assert.match(preload, /ipcRenderer\.on\("shell:launch-pirate"/);
  assert.match(main, /wc\.send\("shell:launch-pirate"\)|webContents\.send\("shell:launch-pirate"\)/);
  assert.equal(/Launch pirate game/.test(chrome), false);
  assert.match(chrome, /HINT_AMBIENT = "Click to return to the shop"/);
  assert.match(chrome, /dismissEvents = \["click", "auxclick"\]/);
});

test("Launch pirate never silently no-ops: status IPC, recovery, visibility flaps", () => {
  const chrome = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  const preload = fs.readFileSync(path.join(__dirname, "..", "src", "preload.js"), "utf8");
  const main = fs.readFileSync(path.join(__dirname, "..", "src", "main.js"), "utf8");
  assert.match(chrome, /return \{ ok: false, reason: "canvas-2d-unavailable" \}/);
  assert.match(chrome, /reportStatus\("launch-aborted"/);
  assert.match(chrome, /cleared-failed-latch/);
  assert.match(chrome, /function isOverlayVisible/);
  assert.match(chrome, /function refreshLayout/);
  assert.match(chrome, /pinHostToViewport/);
  assert.match(chrome, /100vw/);
  assert.equal(/width: "0"/.test(chrome), false);
  assert.match(preload, /overlay-not-visible/);
  assert.match(preload, /launch-ok/);
  assert.match(chrome, /Force wake: document\.hidden must not block/);
  assert.match(chrome, /Keep the pirate overlay alive across Windows visibility flaps/);
  assert.match(chrome, /if \(overlay\.classList\.contains\("on"\)\) \{\s*appActive = true;/);
  assert.match(chrome, /idle-spawn-aborted/);
  assert.match(chrome, /idle-recovered/);
  assert.match(preload, /shell:pirate-status/);
  assert.match(preload, /reportPirateStatus/);
  assert.match(preload, /chrome-not-mounted/);
  assert.match(preload, /onStatus:/);
  assert.match(preload, /isOverlayVisible/);
  assert.match(main, /async function launchPirateFromSettings/);
  assert.match(main, /pirate: menu-click/);
  assert.match(main, /pirate: launch-requested/);
  assert.match(main, /pirate: launch-aborted/);
  assert.match(main, /pirate: in-page-failed/);
  assert.match(main, /no-renderer-ack/);
  assert.match(main, /Could not open the pirate game/);
  assert.match(main, /shell:pirate-status/);
  assert.match(main, /tryPirateShellOverlay/);
  assert.match(main, /attachPirateShellOverlay/);
  assert.match(main, /openPirateGameWindow/);
  assert.match(main, /tryDedicatedPirateWindow/);
  assert.match(main, /last-resort dedicated window/);
  assert.match(main, /console\.log\("pirate: menu-click"\)/);
  assert.match(main, /console\.log\("pirate: launch-requested from-settings"\)/);
  assert.match(chrome, /pinHostToViewport/);
  assert.match(chrome, /ensureHostAttached/);
  assert.match(chrome, /refreshLayout/);
  assert.match(preload, /afterPaint/);
  assert.match(preload, /dismissOverlay/);
});

test("pirate shell overlay preferred over dedicated window", () => {
  const root = path.join(__dirname, "..");
  assert.ok(fs.existsSync(path.join(root, "assets", "pirate-game.html")));
  assert.ok(fs.existsSync(path.join(root, "src", "pirate-preload.js")));
  assert.ok(fs.existsSync(path.join(root, "src", "pirate-window.js")));
  const pirateWindow = fs.readFileSync(path.join(root, "src", "pirate-window.js"), "utf8");
  const piratePreload = fs.readFileSync(path.join(root, "src", "pirate-preload.js"), "utf8");
  const main = fs.readFileSync(path.join(root, "src", "main.js"), "utf8");
  assert.match(pirateWindow, /function attachPirateShellOverlay/);
  assert.match(pirateWindow, /function openPirateGameWindow/);
  assert.match(pirateWindow, /pirate-game\.html/);
  assert.match(pirateWindow, /pirate-preload\.js/);
  assert.match(pirateWindow, /WebContentsView/);
  assert.match(piratePreload, /mountShellChrome/);
  assert.match(piratePreload, /launchOnly:\s*true/);
  assert.match(piratePreload, /shell:pirate-overlay-close/);
  assert.match(piratePreload, /shell:pirate-relaunch/);
  const inPageAt = main.indexOf("tryInPagePirateLaunch");
  const shellAt = main.indexOf("tryPirateShellOverlay");
  const dedicatedAt = main.indexOf("tryDedicatedPirateWindow");
  assert.ok(inPageAt > 0 && shellAt > inPageAt && dedicatedAt > shellAt);
});

test("package version is 1.5.54", () => {
  const pkg = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "package.json"), "utf8"));
  assert.equal(pkg.version, "1.5.54");
});

test("Pirate idle overlay is Settings-toggleable; Launch pirate stays available", () => {
  const chrome = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  const preload = fs.readFileSync(path.join(__dirname, "..", "src", "preload.js"), "utf8");
  const main = fs.readFileSync(path.join(__dirname, "..", "src", "main.js"), "utf8");
  const menu = fs.readFileSync(path.join(__dirname, "..", "src", "app-menu.js"), "utf8");
  assert.match(chrome, /function setIdleEnabled/);
  assert.match(chrome, /let idleEnabled = options\.idleEnabled !== false/);
  assert.match(chrome, /if \(!idleEnabled\) return;/);
  assert.match(chrome, /launchOnly \|\| !idleEnabled/);
  assert.match(preload, /idleEnabled/);
  assert.match(preload, /shell:pirate-idle-pref/);
  assert.match(preload, /setIdleEnabled/);
  assert.match(main, /createPirateIdlePref/);
  assert.match(main, /onTogglePirateIdleOverlay/);
  assert.match(main, /broadcastPirateIdlePref/);
  assert.match(main, /shell:pirate-idle-pref/);
  assert.match(menu, /label: "Pirate idle overlay"/);
  assert.match(menu, /weaker PCs/);
  assert.match(menu, /Launch pirate game still works/);
  assert.match(menu, /label: "Launch pirate game"/);
});

test("death screen shows shop day, week, month, and this revision", () => {
  const chrome = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  const preload = fs.readFileSync(path.join(__dirname, "..", "src", "preload.js"), "utf8");
  const piratePreload = fs.readFileSync(path.join(__dirname, "..", "src", "pirate-preload.js"), "utf8");
  const main = fs.readFileSync(path.join(__dirname, "..", "src", "main.js"), "utf8");
  const menu = fs.readFileSync(path.join(__dirname, "..", "src", "app-menu.js"), "utf8");
  assert.match(chrome, /wreck-boards/);
  assert.match(chrome, /paintShopBoards/);
  assert.match(chrome, /pirateBoard\.BOARD_IDS/);
  assert.match(chrome, /submitPirateScore\(snapshot\)/);
  assert.equal(/person:\s*run\.|person:\s*snapshot/.test(chrome), false);
  assert.match(preload, /submitPirateScore: \(run\) => ipcRenderer\.invoke\("shell:pirate-board", run\)/);
  assert.match(piratePreload, /shell:pirate-board/);
  assert.match(main, /shell:pirate-board/);
  assert.match(main, /version: app\.getVersion\(\)/);
  assert.match(main, /Pirate leaderboard/);
  assert.match(menu, /label: "Pirate leaderboard"/);
  assert.equal(/Launch pirate game/.test(chrome), false);
});

test("combat sails the whole overlay, not a lower water band", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.equal(/h \* 0\.42/.test(source), false);
  assert.match(source, /Whole overlay is the sea/);
  assert.match(source, /combat\.seaBounds\(window\.innerWidth, window\.innerHeight\)/);
  assert.match(source, /A sails left/);
  assert.equal(/turns the nose/.test(source), false);
});

test("combat has sound and the screensaver stays quiet", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.match(source, /require\("\.\/pirate-audio"\)/);
  assert.match(source, /audio\.startBed\(\)/);
  assert.match(source, /audio\.stopBed\(\)/);
  assert.match(source, /audio\.cue\("shot"\)/);
  assert.match(source, /"player-hit"/);
  assert.match(source, /audio\.cue\(ship\.role === "player" \? "wreck" : "sink"\)/);
  assert.match(source, /audio\.cue\("upgrade"\)/);
  assert.match(source, /audio\.cue\("levelup"\)/);
  assert.match(source, /audio\.cue\("evolve"\)/);
  assert.match(source, /audio\.cue\("gem"\)/);
  assert.match(source, /audio\.cue\("aura"\)/);
  assert.match(source, /audio\.cue\("prestige"\)/);
  assert.match(source, /Ambient broadsides stay silent/);
  const start = source.indexOf("function maybeFire");
  const end = source.indexOf("function stepShips");
  assert.ok(start > 0 && end > start);
  assert.equal(/audio\./.test(source.slice(start, end)), false);
});

test("survivors polish keeps shared art, draft HUD, and A8 perf caps", () => {
  const chrome = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  const art = fs.readFileSync(path.join(__dirname, "..", "src", "idle-art.js"), "utf8");
  assert.match(chrome, /survivorsPerfBudget/);
  assert.match(chrome, /vacuumGems/);
  assert.match(chrome, /class="dim"/);
  assert.match(chrome, /passives/);
  assert.match(chrome, /WEAPON_GLYPH/);
  assert.match(chrome, /hitStop/);
  assert.match(chrome, /mortar/);
  assert.match(chrome, /bombard/);
  assert.match(art, /function drawMonsterSprite/);
  assert.match(art, /function drawAuraRing/);
  assert.match(art, /function drawIdleScenery/);
  assert.match(art, /Soft sparkle foam/);
  assert.match(art, /kind === "ray"/);
  assert.ok(fs.existsSync(path.join(__dirname, "..", "archive", "pirate-classic", "idle-combat.js")));
});

test("the Yard says what each refit does and the wreck screen owns the window", () => {
  const source = fs.readFileSync(path.join(__dirname, "..", "src", "shell-chrome.js"), "utf8");
  assert.match(source, /function setChip\(button, title, detail\)/);
  assert.match(source, /\$\{spec\.blurb\} · \$\{spec\.cost\} doubloons · \$\{rank\} of \$\{spec\.max\}/);
  assert.match(source, /\.hud:has\(\.wreck:not\(\[hidden\]\)\) \.panel/);
  assert.match(source, /scrollbar-width: thin/);
  assert.match(source, /s\.reloadT \+= OPENING_GRACE_S/);
  assert.equal(/needs \$\{\(cost/.test(source), false);
});

test("the widget names its buttons and its empty views", () => {
  const html = fs.readFileSync(path.join(__dirname, "..", "assets", "widget.html"), "utf8");
  assert.match(html, /id="btn-refresh"[^>]*>Refresh</);
  assert.match(html, /id="btn-lock"[^>]*>Lock</);
  assert.match(html, /No cars on the lot right now\./);
  assert.match(html, /Nothing on the book today\./);
  assert.match(html, /id="loading">Loading…</);
  assert.equal(/[↻▣⊘]/.test(html), false);
  assert.equal(/View: \$\{/.test(html), false);
});
