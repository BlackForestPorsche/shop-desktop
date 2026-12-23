"use strict";

/**
 * Desk bridge request checks. The shared Bearer must not be readable by an
 * arbitrary website on this PC.
 *
 * - Local secret: generated on this machine, stored mode 0600 next to the
 *   widget session file. Never logged. Never a repo constant.
 * - CORS: shop origin and the installed Desk extension origin only.
 * - GET /v1/widget-session, lock, follow, session publish, and session delete:
 *   every caller, including the installed Desk extension, needs the local secret, or
 *   proof that it knows the secret (bridge-proof.js).
 * - Host: loopback only, so a DNS-rebinding page cannot treat the bridge as
 *   same-origin.
 */

const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { widgetSessionDir } = require("./widget-session-path");
const { renameWithRetry } = require("./fs-atomic");
const { PROOF_HEADER } = require("./bridge-proof");

const SECRET_FILE_NAME = "desk-bridge-secret";
const SECRET_HEADER = "x-blackforest-bridge-secret";
const SHOP_ORIGINS = new Set([
  "https://shop.blackforestautomotive.com",
  "https://www.shop.blackforestautomotive.com",
]);
/** Firefox add-on id. The Origin header uses the profile UUID, not this id. */
const DESK_GECKO_ID = "black-forest-desk@blackforestautomotive.com";
/** Chrome Web Store item id for Black Forest Desk. */
const DESK_CHROME_WEBSTORE_ID = "dghgdpkokecjeffbkghjahhhipdhlnkk";
/** Current unpacked Desk still matches by name until every desk uses a store id or standard folder. */
const DESK_EXTENSION_NAME = "Black Forest Desk";

function bridgeSecretPath(env = process.env, platform = process.platform) {
  return path.join(widgetSessionDir(env, platform), SECRET_FILE_NAME);
}

function readBridgeSecretFile(file) {
  try {
    const value = fs.readFileSync(file, "utf8").trim();
    return value.length >= 32 ? value : "";
  } catch {
    return "";
  }
}

/**
 * Read the machine secret, creating it on first Tools start.
 * Returns "" only when the file cannot be written.
 */
function ensureBridgeSecret(env = process.env, platform = process.platform) {
  const file = bridgeSecretPath(env, platform);
  const existing = readBridgeSecretFile(file);
  if (existing) {
    return existing;
  }
  const secret = crypto.randomBytes(32).toString("hex");
  const dir = path.dirname(file);
  try {
    fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
    if (platform !== "win32") {
      try {
        fs.chmodSync(dir, 0o700);
      } catch {
        // Best effort.
      }
    }
    const tmp = `${file}.${process.pid}.tmp`;
    fs.writeFileSync(tmp, `${secret}\n`, { encoding: "utf8", mode: 0o600 });
    renameWithRetry(tmp, file);
    if (platform !== "win32") {
      try {
        fs.chmodSync(file, 0o600);
      } catch {
        // Best effort.
      }
    }
    return secret;
  } catch {
    try {
      fs.unlinkSync(`${file}.${process.pid}.tmp`);
    } catch {
      // ignore
    }
    return readBridgeSecretFile(file);
  }
}

function chromeExtensionIdForPath(extensionPath, platform = process.platform) {
  const raw = String(extensionPath || "");
  if (!raw) {
    return "";
  }
  let normalized = raw;
  if (platform === "win32" && /^[a-z]:/.test(normalized)) {
    normalized = normalized[0].toUpperCase() + normalized.slice(1);
  }
  const bytes =
    platform === "win32" ? Buffer.from(normalized, "utf16le") : Buffer.from(normalized, "utf8");
  const hash = crypto.createHash("sha256").update(bytes).digest();
  let id = "";
  for (let i = 0; i < 16; i += 1) {
    id += String.fromCharCode(97 + (hash[i] >> 4));
    id += String.fromCharCode(97 + (hash[i] & 15));
  }
  return id;
}

function readJsonFile(file) {
  try {
    return JSON.parse(fs.readFileSync(file, "utf8"));
  } catch {
    return null;
  }
}

function firefoxProfileDirs(env, platform, homedir) {
  const roots = [];
  if (platform === "win32") {
    const appData = env.APPDATA || path.join(homedir, "AppData", "Roaming");
    roots.push(path.join(appData, "Mozilla", "Firefox", "Profiles"));
  } else {
    roots.push(path.join(homedir, ".mozilla", "firefox"));
    roots.push(path.join(homedir, "snap", "firefox", "common", ".mozilla", "firefox"));
    roots.push(path.join(homedir, ".var", "app", "org.mozilla.firefox", ".mozilla", "firefox"));
  }
  const dirs = [];
  for (const root of roots) {
    let entries = [];
    try {
      entries = fs.readdirSync(root, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      if (entry.isDirectory()) {
        dirs.push(path.join(root, entry.name));
      }
    }
  }
  return dirs;
}

function firefoxDeskUuid(profileDir) {
  let prefs = "";
  try {
    prefs = fs.readFileSync(path.join(profileDir, "prefs.js"), "utf8");
  } catch {
    return "";
  }
  const match = prefs.match(/user_pref\("extensions\.webextensions\.uuids",\s*"(.*)"\);/);
  if (!match) {
    return "";
  }
  let parsed;
  try {
    parsed = JSON.parse(match[1].replace(/\\"/g, '"').replace(/\\\\/g, "\\"));
  } catch {
    return "";
  }
  const uuid = String(parsed && parsed[DESK_GECKO_ID] ? parsed[DESK_GECKO_ID] : "").toLowerCase();
  if (!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(uuid)) {
    return "";
  }
  const extensions = readJsonFile(path.join(profileDir, "extensions.json"));
  if (extensions && Array.isArray(extensions.addons)) {
    const addon = extensions.addons.find((item) => item && item.id === DESK_GECKO_ID);
    if (!addon || addon.active === false) {
      return "";
    }
  }
  return uuid;
}

function chromiumUserDataDirs(env, platform, homedir) {
  if (platform === "win32") {
    const local = env.LOCALAPPDATA || path.join(homedir, "AppData", "Local");
    return [
      path.join(local, "Google", "Chrome", "User Data"),
      path.join(local, "Microsoft", "Edge", "User Data"),
      path.join(local, "Chromium", "User Data"),
    ];
  }
  const config = env.XDG_CONFIG_HOME || path.join(homedir, ".config");
  return [
    path.join(config, "google-chrome"),
    path.join(config, "chromium"),
    path.join(config, "microsoft-edge"),
  ];
}

function knownDeskExtensionDirs(env, platform, homedir) {
  const dirs = [path.join(homedir, "label-connect", "extension", "chromium")];
  if (platform === "win32") {
    const local = env.LOCALAPPDATA || path.join(homedir, "AppData", "Local");
    dirs.push(path.join(local, "BlackForest", "Desk-chromium"));
  }
  return dirs;
}

function chromiumProfileDirs(userDataDir) {
  let entries = [];
  try {
    entries = fs.readdirSync(userDataDir, { withFileTypes: true });
  } catch {
    return [];
  }
  return entries
    .filter((entry) => entry.isDirectory() && (entry.name === "Default" || /^Profile \d+$/.test(entry.name)))
    .map((entry) => path.join(userDataDir, entry.name));
}

function chromiumDeskIdsFromProfile(profileDir, knownDirs) {
  const ids = [];
  const sameCase = (dir) => (process.platform === "win32" ? path.resolve(dir).toLowerCase() : path.resolve(dir));
  const known = new Set(knownDirs.map(sameCase));
  for (const file of ["Preferences", "Secure Preferences"]) {
    const prefs = readJsonFile(path.join(profileDir, file));
    const settings = prefs && prefs.extensions && prefs.extensions.settings;
    if (!settings || typeof settings !== "object") {
      continue;
    }
    for (const [id, info] of Object.entries(settings)) {
      if (!/^[a-p]{32}$/.test(id) || !info || typeof info !== "object") {
        continue;
      }
      if (info.state === 0) {
        continue;
      }
      const manifestName = info.manifest && info.manifest.name;
      const extensionPath = info.path ? sameCase(String(info.path)) : "";
      if (
        id === DESK_CHROME_WEBSTORE_ID ||
        manifestName === DESK_EXTENSION_NAME ||
        (extensionPath && known.has(extensionPath))
      ) {
        ids.push(id);
      }
    }
  }
  return ids;
}

/**
 * Desks loaded from another folder: a person lists their ids (chrome://extensions shows
 * them), one per line, in this file next to the Tools session file.
 */
const EXTRA_DESK_IDS_FILE = "desk-extension-ids.txt";

function extraDeskExtensionIds(dir) {
  try {
    const lines = fs.readFileSync(path.join(dir, EXTRA_DESK_IDS_FILE), "utf8").split(/\r?\n/);
    return lines.map((line) => line.trim()).filter((line) => /^[a-p]{32}$/.test(line));
  } catch {
    return [];
  }
}

/**
 * Origins current Desk actually sends. Firefox uses a per-profile UUID, and an
 * unpacked Chromium install uses an id derived from its folder, so those are
 * read from this user's browser profiles. Other extension origins stay denied.
 */
function deskExtensionOrigins(
  env = process.env,
  platform = process.platform,
  homedir = os.homedir(),
) {
  const origins = new Set([`chrome-extension://${DESK_CHROME_WEBSTORE_ID}`]);
  for (const profileDir of firefoxProfileDirs(env, platform, homedir)) {
    const uuid = firefoxDeskUuid(profileDir);
    if (uuid) {
      origins.add(`moz-extension://${uuid}`);
    }
  }
  for (const id of extraDeskExtensionIds(widgetSessionDir(env, platform, homedir))) {
    origins.add(`chrome-extension://${id}`);
  }
  const knownDirs = knownDeskExtensionDirs(env, platform, homedir);
  for (const dir of knownDirs) {
    const id = chromeExtensionIdForPath(dir, platform);
    if (id) {
      origins.add(`chrome-extension://${id}`);
    }
  }
  for (const userDataDir of chromiumUserDataDirs(env, platform, homedir)) {
    for (const profileDir of chromiumProfileDirs(userDataDir)) {
      for (const id of chromiumDeskIdsFromProfile(profileDir, knownDirs)) {
        origins.add(`chrome-extension://${id}`);
      }
    }
  }
  return origins;
}

const NO_ORIGINS = new Set();

/**
 * Installed Desk origins that matter for one request. The browser profiles are read
 * again at most every `keepMs`. An extension that is not in the list triggers an early
 * re-read, at most once per `missMs`, so a Desk installed a moment ago works at once.
 * Any other origin never touches the disk.
 */
function createDeskOriginCache({
  read = deskExtensionOrigins,
  now = () => performance.now(),
  keepMs = 30_000,
  missMs = 2_000,
} = {}) {
  let origins = null;
  let readAt = 0;
  return (origin) => {
    const value = String(origin || "").trim();
    if (!/^(?:chrome|moz)-extension:\/\//.test(value)) {
      return NO_ORIGINS;
    }
    const age = now() - readAt;
    if (!origins || age >= keepMs || (age >= missMs && !origins.has(value))) {
      origins = read();
      readAt = now();
    }
    return origins;
  };
}

function isDeskExtensionOrigin(origin, deskOrigins = deskExtensionOrigins()) {
  const value = String(origin || "").trim();
  return Boolean(value) && deskOrigins.has(value);
}

/** Echo this Origin, or "" when the browser must not read the response. */
function allowedCorsOrigin(origin, deskOrigins = deskExtensionOrigins()) {
  const value = String(origin || "").trim();
  if (!value) {
    return "";
  }
  if (SHOP_ORIGINS.has(value) || isDeskExtensionOrigin(value, deskOrigins)) {
    return value;
  }
  return "";
}

/**
 * DNS-rebinding defense. Browsers send the name they navigated to, not the
 * address it resolved to after the rebind.
 */
function isLoopbackHostHeader(hostHeader) {
  const raw = String(hostHeader || "")
    .trim()
    .toLowerCase();
  if (!raw) {
    return false;
  }
  let host = raw;
  if (raw.startsWith("[")) {
    const end = raw.indexOf("]");
    if (end < 0) {
      return false;
    }
    host = raw.slice(1, end);
    const rest = raw.slice(end + 1);
    if (rest && !/^:\d+$/.test(rest)) {
      return false;
    }
  } else if (raw.includes(":")) {
    const parts = raw.split(":");
    // Bare IPv6 (::1) has more than one colon and no port brackets.
    if (parts.length === 2) {
      if (!/^\d+$/.test(parts[1])) {
        return false;
      }
      host = parts[0];
    }
  }
  return host === "127.0.0.1" || host === "localhost" || host === "::1";
}

function presentedBridgeSecret(req) {
  const headers = (req && req.headers) || {};
  const direct = headers[SECRET_HEADER];
  if (typeof direct === "string" && direct.trim()) {
    return direct.trim();
  }
  const auth = String(headers.authorization || "");
  const match = auth.match(/^Bearer\s+(\S+)\s*$/i);
  return match ? match[1] : "";
}

function secretsMatch(presented, expected) {
  const left = Buffer.from(String(presented || ""), "utf8");
  const right = Buffer.from(String(expected || ""), "utf8");
  if (!left.length || !right.length || left.length !== right.length) {
    return false;
  }
  return crypto.timingSafeEqual(left, right);
}

/**
 * GET /v1/widget-session, lock, follow, publish, and delete all need the
 * machine-local secret. A Desk extension Origin is not enough on its own.
 * deskOrigins stays in the signature so callers can keep passing the CORS set.
 */
function bridgeCallerAuthorized(req, bridgeSecret, deskOrigins = deskExtensionOrigins()) {
  void deskOrigins;
  if (!bridgeSecret) {
    return { ok: false, status: 503, error: "bridge_secret_unavailable" };
  }
  if (!secretsMatch(presentedBridgeSecret(req), bridgeSecret)) {
    return { ok: false, status: 401, error: "unauthorized" };
  }
  return { ok: true };
}

function bridgeCorsHeaders(req, deskOrigins = deskExtensionOrigins()) {
  const origin = allowedCorsOrigin(req && req.headers ? req.headers.origin : "", deskOrigins);
  const headers = {
    "Cache-Control": "no-store",
    "Access-Control-Allow-Methods": "GET, POST, DELETE, OPTIONS",
    "Access-Control-Allow-Headers":
      "Accept, Content-Type, Authorization, X-Blackforest-Bridge-Secret, X-Blackforest-Bridge-Auth",
    "Access-Control-Expose-Headers": PROOF_HEADER,
    // Shop is HTTPS. Chromium on Linux will not call this loopback bridge
    // without Private Network Access on the preflight.
    "Access-Control-Allow-Private-Network": "true",
    Vary: "Origin",
  };
  if (origin) {
    headers["Access-Control-Allow-Origin"] = origin;
  }
  return headers;
}

module.exports = {
  SECRET_FILE_NAME,
  SECRET_HEADER,
  SHOP_ORIGINS,
  DESK_GECKO_ID,
  DESK_CHROME_WEBSTORE_ID,
  bridgeSecretPath,
  ensureBridgeSecret,
  chromeExtensionIdForPath,
  deskExtensionOrigins,
  createDeskOriginCache,
  isDeskExtensionOrigin,
  allowedCorsOrigin,
  isLoopbackHostHeader,
  presentedBridgeSecret,
  secretsMatch,
  bridgeCallerAuthorized,
  bridgeCorsHeaders,
};
