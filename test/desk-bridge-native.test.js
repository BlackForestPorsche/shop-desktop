"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { PassThrough } = require("node:stream");
const { HOST_NAME, replyFor, readNativeMessage, writeNativeMessage } = require("../src/desk-bridge-native-host");
const { installDeskBridgeNativeHost, chromiumExtensionIds } = require("../src/desk-bridge-native-install");
const { DESK_CHROME_WEBSTORE_ID, bridgeSecretPath } = require("../src/desk-bridge-auth");

test("native host replies with the machine secret and does not echo it in errors", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "bf-native-host-"));
  const env = { ...process.env, XDG_DATA_HOME: dir, LOCALAPPDATA: dir };
  try {
    const reply = replyFor({ type: "getBridgeSecret" }, env, process.platform);
    assert.equal(reply.ok, true);
    assert.equal(typeof reply.secret, "string");
    assert.equal(reply.secret.length >= 32, true);
    const stored = fs.readFileSync(bridgeSecretPath(env, process.platform), "utf8").trim();
    assert.equal(reply.secret, stored);
    const unknown = replyFor({ type: "nope" }, env, process.platform);
    assert.equal(unknown.ok, false);
    assert.equal(unknown.secret, undefined);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("native messaging frames round-trip", async () => {
  const stdin = new PassThrough();
  const stdout = new PassThrough();
  const chunks = [];
  stdout.on("data", (chunk) => chunks.push(chunk));
  writeNativeMessage({ type: "getBridgeSecret" }, stdout);
  const framed = Buffer.concat(chunks);
  stdin.end(framed);
  const message = await readNativeMessage(stdin);
  assert.deepEqual(message, { type: "getBridgeSecret" });
});

test("native host install writes Firefox and Chromium manifests without the secret", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bf-native-install-"));
  const env = { ...process.env, HOME: home, XDG_DATA_HOME: path.join(home, "data"), XDG_CONFIG_HOME: path.join(home, ".config") };
  try {
    const result = installDeskBridgeNativeHost({
      env,
      platform: "linux",
      homedir: home,
      appRoot: path.join(__dirname, ".."),
      deskExtensionOrigins: [`chrome-extension://${DESK_CHROME_WEBSTORE_ID}`],
    });
    assert.equal(result.ok, true);
    assert.deepEqual(result.ids, [DESK_CHROME_WEBSTORE_ID]);
    const firefoxManifest = path.join(home, ".mozilla", "native-messaging-hosts", `${HOST_NAME}.json`);
    const chromeManifest = path.join(home, ".config", "google-chrome", "NativeMessagingHosts", `${HOST_NAME}.json`);
    const firefox = JSON.parse(fs.readFileSync(firefoxManifest, "utf8"));
    const chrome = JSON.parse(fs.readFileSync(chromeManifest, "utf8"));
    assert.equal(firefox.allowed_extensions[0], "black-forest-desk@blackforestautomotive.com");
    assert.equal(chrome.allowed_origins[0], `chrome-extension://${DESK_CHROME_WEBSTORE_ID}/`);
    const launcher = fs.readFileSync(result.launcher, "utf8");
    assert.equal(launcher.includes("desk-bridge-native-host.js"), true);
    const secretFile = bridgeSecretPath(env, "linux");
    const secret = fs.readFileSync(secretFile, "utf8").trim();
    assert.equal(fs.readFileSync(firefoxManifest, "utf8").includes(secret), false);
    assert.equal(fs.readFileSync(chromeManifest, "utf8").includes(secret), false);
    assert.equal(launcher.includes(secret), false);
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("chromiumExtensionIds keeps only chrome extension origins", () => {
  assert.deepEqual(
    chromiumExtensionIds([
      `chrome-extension://${DESK_CHROME_WEBSTORE_ID}`,
      "moz-extension://aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
    ]),
    [DESK_CHROME_WEBSTORE_ID],
  );
});
