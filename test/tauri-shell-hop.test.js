"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const {
  assetUrl,
  preferMarkerPath,
  isPreferTauri,
  setPreferTauri,
  existingHopArtifact,
  localHopArtifactPath,
  WIN_ASSET,
  LINUX_ASSET,
  TAG,
  PREFER_NAME,
} = require("../src/tauri-shell-hop");

test("asset URLs use floating tauri-demo tag and stable names", () => {
  assert.equal(TAG, "tauri-demo");
  assert.equal(PREFER_NAME, "prefer-tauri-shell");
  assert.match(assetUrl(WIN_ASSET), /\/releases\/download\/tauri-demo\/Black\.Forest\.Tools-Tauri-Setup\.exe$/);
  assert.match(assetUrl(LINUX_ASSET), /\/releases\/download\/tauri-demo\/Black\.Forest\.Tools-Tauri\.AppImage$/);
});

test("prefer marker round-trip under temp data home", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bf-tauri-hop-"));
  const env = { ...process.env, XDG_DATA_HOME: home, LOCALAPPDATA: home };
  const platform = process.platform === "win32" ? "win32" : "linux";
  assert.equal(isPreferTauri(env, platform), false);
  setPreferTauri(true, env, platform);
  assert.equal(isPreferTauri(env, platform), true);
  assert.ok(fs.existsSync(preferMarkerPath(env, platform)));
  setPreferTauri(false, env, platform);
  assert.equal(isPreferTauri(env, platform), false);
});

test("BF_PREFER_TAURI=1 forces prefer without marker file", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bf-tauri-hop-env-"));
  const env = { ...process.env, XDG_DATA_HOME: home, LOCALAPPDATA: home, BF_PREFER_TAURI: "1" };
  const platform = process.platform === "win32" ? "win32" : "linux";
  assert.equal(isPreferTauri(env, platform), true);
});

test("existingHopArtifact detects prior download under tauri-hop", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bf-tauri-hop-local-"));
  const env = { ...process.env, XDG_DATA_HOME: home, LOCALAPPDATA: home };
  const platform = process.platform === "win32" ? "win32" : "linux";
  assert.equal(existingHopArtifact({ env, platform }), null);
  const dest = localHopArtifactPath({ env, platform });
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.writeFileSync(dest, "fake-binary\n");
  assert.equal(existingHopArtifact({ env, platform }), dest);
});
