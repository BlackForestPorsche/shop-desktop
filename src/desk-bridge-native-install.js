"use strict";

/**
 * Register the Desk native-messaging host so the installed extension can read
 * the machine-local bridge secret. Does not log the secret.
 */

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const {
  DESK_GECKO_ID,
  deskExtensionOrigins,
  ensureBridgeSecret,
} = require("./desk-bridge-auth");
const { widgetSessionDir } = require("./widget-session-path");
const { HOST_NAME } = require("./desk-bridge-native-host");
const { resolveNodeRuntime } = require("./labels-server");

function chromiumExtensionIds(origins) {
  const ids = [];
  for (const origin of origins) {
    const match = /^chrome-extension:\/\/([a-p]{32})$/.exec(String(origin || ""));
    if (match) ids.push(match[1]);
  }
  return [...new Set(ids)];
}

function linuxHostDirs(env, homedir) {
  const config = env.XDG_CONFIG_HOME || path.join(homedir, ".config");
  return {
    firefox: [
      path.join(homedir, ".mozilla", "native-messaging-hosts"),
      path.join(homedir, "snap", "firefox", "common", ".mozilla", "native-messaging-hosts"),
      path.join(homedir, ".var", "app", "org.mozilla.firefox", ".mozilla", "native-messaging-hosts"),
    ],
    chromium: [
      path.join(config, "google-chrome", "NativeMessagingHosts"),
      path.join(config, "chromium", "NativeMessagingHosts"),
      path.join(config, "microsoft-edge", "NativeMessagingHosts"),
    ],
  };
}

function writeJson(file, value) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`, { encoding: "utf8", mode: 0o600 });
}

function writeLauncher({ dir, hostScript, platform, env }) {
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  if (platform === "win32") {
    const runtime = resolveNodeRuntime(env, { platform });
    const launcher = path.join(dir, "desk-bridge-native-host.bat");
    const lines = ["@echo off"];
    if (runtime.asNode) {
      lines.push("set ELECTRON_RUN_AS_NODE=1");
    }
    lines.push(`"${runtime.bin}" "${hostScript}" %*`);
    fs.writeFileSync(launcher, `${lines.join("\r\n")}\r\n`, { encoding: "utf8" });
    return launcher;
  }
  const launcher = path.join(dir, "desk-bridge-native-host");
  const body = `#!/bin/sh\nexec node ${JSON.stringify(hostScript)} "$@"\n`;
  fs.writeFileSync(launcher, body, { encoding: "utf8", mode: 0o700 });
  try {
    fs.chmodSync(launcher, 0o700);
  } catch {
    // Best effort.
  }
  return launcher;
}

function firefoxManifest(launcher) {
  return {
    name: HOST_NAME,
    description: "Black Forest Desk bridge secret",
    path: launcher,
    type: "stdio",
    allowed_extensions: [DESK_GECKO_ID],
  };
}

function chromiumManifest(launcher, ids) {
  return {
    name: HOST_NAME,
    description: "Black Forest Desk bridge secret",
    path: launcher,
    type: "stdio",
    allowed_origins: ids.map((id) => `chrome-extension://${id}/`),
  };
}

function registerWindows(manifestPath, env = process.env) {
  const keys = [
    `HKCU\\Software\\Mozilla\\NativeMessagingHosts\\${HOST_NAME}`,
    `HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\${HOST_NAME}`,
    `HKCU\\Software\\Microsoft\\Edge\\NativeMessagingHosts\\${HOST_NAME}`,
    `HKCU\\Software\\Chromium\\NativeMessagingHosts\\${HOST_NAME}`,
  ];
  for (const key of keys) {
    spawnSync("reg", ["add", key, "/ve", "/t", "REG_SZ", "/d", manifestPath, "/f"], {
      stdio: "ignore",
      env,
      windowsHide: true,
    });
  }
}

/**
 * Create the secret if needed and register the native host for this user.
 * Returns { ok, launcher } without the secret value.
 */
function installDeskBridgeNativeHost(opts = {}) {
  const env = opts.env || process.env;
  const platform = opts.platform || process.platform;
  const homedir = opts.homedir || os.homedir();
  const appRoot = opts.appRoot || path.join(__dirname, "..");
  ensureBridgeSecret(env, platform);
  const hostScript = path.join(appRoot, "src", "desk-bridge-native-host.js");
  if (!fs.existsSync(hostScript)) {
    return { ok: false, error: "host_missing" };
  }
  const dir = widgetSessionDir(env, platform, homedir);
  const launcher = writeLauncher({ dir, hostScript, platform, env });
  const origins = opts.deskExtensionOrigins || deskExtensionOrigins(env, platform, homedir);
  const ids = chromiumExtensionIds(origins);
  if (platform === "win32") {
    const firefoxManifestPath = path.join(dir, `${HOST_NAME}.firefox.json`);
    const chromiumManifestPath = path.join(dir, `${HOST_NAME}.chromium.json`);
    writeJson(firefoxManifestPath, firefoxManifest(launcher));
    writeJson(chromiumManifestPath, chromiumManifest(launcher, ids));
    if (opts.registerWindows !== false) {
      registerWindows(firefoxManifestPath, env);
      // Chromium browsers read their own key; point Chrome/Edge/Chromium at the chromium manifest.
      for (const key of [
        `HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\${HOST_NAME}`,
        `HKCU\\Software\\Microsoft\\Edge\\NativeMessagingHosts\\${HOST_NAME}`,
        `HKCU\\Software\\Chromium\\NativeMessagingHosts\\${HOST_NAME}`,
      ]) {
        spawnSync("reg", ["add", key, "/ve", "/t", "REG_SZ", "/d", chromiumManifestPath, "/f"], {
          stdio: "ignore",
          env,
          windowsHide: true,
        });
      }
    }
    return { ok: true, launcher, ids };
  }
  const dirs = linuxHostDirs(env, homedir);
  for (const folder of dirs.firefox) {
    writeJson(path.join(folder, `${HOST_NAME}.json`), firefoxManifest(launcher));
  }
  for (const folder of dirs.chromium) {
    writeJson(path.join(folder, `${HOST_NAME}.json`), chromiumManifest(launcher, ids));
  }
  return { ok: true, launcher, ids };
}

if (require.main === module) {
  const result = installDeskBridgeNativeHost({
    appRoot: process.argv[2] || path.join(__dirname, ".."),
  });
  if (!result.ok) {
    process.exitCode = 1;
  }
}

module.exports = {
  HOST_NAME,
  chromiumExtensionIds,
  installDeskBridgeNativeHost,
};
