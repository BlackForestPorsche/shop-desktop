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
  prepareTauriHop,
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

const HOP = { platform: "linux", available: true, url: assetUrl(LINUX_ASSET) };

test("prepareTauriHop refuses under hard mem pressure and without a published file", async () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bf-tauri-hop-no-"));
  const env = { XDG_DATA_HOME: home };
  const hop = (extra) => prepareTauriHop({ platform: "linux", env, check: async () => ({ ...HOP, ...extra }) });
  assert.equal((await hop({ mem: { pressure: "hard", summary: "full" } })).reason, "mem_pressure_hard");
  assert.equal((await hop({ available: false })).reason, "tauri_assets_missing");
});

test("prepareTauriHop keeps only a complete, signed download once a key is set", async () => {
  const downloadDir = fs.mkdtempSync(path.join(os.tmpdir(), "bf-tauri-hop-sig-"));
  const env = { XDG_DATA_HOME: downloadDir };
  const dest = path.join(downloadDir, LINUX_ASSET);
  const asked = [];
  const seen = [];
  const hop = (extra = {}) =>
    prepareTauriHop({
      platform: "linux",
      env,
      downloadDir,
      check: async () => HOP,
      download: async (url, file) => {
        asked.push(url);
        fs.writeFileSync(file, url.endsWith(".sig") ? "good" : "app");
      },
      publicKey: "key",
      isValid: (text, signature) => {
        seen.push(text);
        return signature === "good";
      },
      ...extra,
    });

  fs.writeFileSync(dest, "left from before");
  assert.equal((await hop()).ok, true);
  assert.deepEqual(asked, [HOP.url, `${HOP.url}.sig`], "an unsigned file is not reused");
  assert.equal(
    seen.at(-1),
    `blackforest-tools-installer-v1\n${LINUX_ASSET}\na172cedcae47474b615c54d510a5d84a8dea3032e958587430b413538be3f333\n`,
  );
  assert.equal(isPreferTauri(env, "linux"), true);
  assert.equal((await hop()).hop.reused, true);
  assert.equal(asked.length, 2);

  setPreferTauri(false, env, "linux");
  fs.writeFileSync(`${dest}.sig`, "bad");
  await assert.rejects(hop({ isValid: () => false }), /not signed by Black Forest/);
  assert.equal(fs.existsSync(dest), false);
  assert.equal(fs.existsSync(`${dest}.sig`), false);
  assert.equal(isPreferTauri(env, "linux"), false);

  const broken = async (_url, file) => {
    fs.writeFileSync(file, "half");
    throw new Error("connection lost");
  };
  await assert.rejects(hop({ download: broken, publicKey: "" }), /connection lost/);
  assert.equal(fs.existsSync(dest), false, "half a download is not left to start");
});

test("downloads refuse an address without https", async () => {
  const { downloadToFile, headOk } = require("../src/tauri-shell-hop");
  await assert.rejects(downloadToFile("http://127.0.0.1:9/x", path.join(os.tmpdir(), "never")), /not https/);
  assert.equal(await headOk("http://127.0.0.1:9/x"), false);
});
