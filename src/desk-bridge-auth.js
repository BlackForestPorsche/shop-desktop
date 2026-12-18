"use strict";

/**
 * Desk bridge request checks. The shared Bearer must not be readable by an
 * arbitrary website on this PC.
 *
 * - Local secret: generated on this machine, stored mode 0600 next to the
 *   widget session file. Never logged. Never a repo constant.
 * - CORS: shop origin and Desk extension origins only.
 * - Host: loopback only, so a DNS-rebinding page cannot treat the bridge as
 *   same-origin.
 */

const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { widgetSessionDir } = require("./widget-session-path");
const { renameWithRetry } = require("./fs-atomic");

const SECRET_FILE_NAME = "desk-bridge-secret";
const SECRET_HEADER = "x-blackforest-bridge-secret";
const SHOP_ORIGINS = new Set([
  "https://shop.blackforestautomotive.com",
  "https://www.shop.blackforestautomotive.com",
]);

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

function isDeskExtensionOrigin(origin) {
  const value = String(origin || "").trim();
  return /^(chrome-extension|moz-extension):\/\/[a-z0-9-]+$/i.test(value);
}

/** Echo this Origin, or "" when the browser must not read the response. */
function allowedCorsOrigin(origin) {
  const value = String(origin || "").trim();
  if (!value) {
    return "";
  }
  if (SHOP_ORIGINS.has(value) || isDeskExtensionOrigin(value)) {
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

function bridgeCorsHeaders(req) {
  const origin = allowedCorsOrigin(req && req.headers ? req.headers.origin : "");
  const headers = {
    "Cache-Control": "no-store",
    "Access-Control-Allow-Methods": "GET, POST, DELETE, OPTIONS",
    "Access-Control-Allow-Headers":
      "Accept, Content-Type, Authorization, X-Blackforest-Bridge-Secret",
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
  bridgeSecretPath,
  ensureBridgeSecret,
  isDeskExtensionOrigin,
  allowedCorsOrigin,
  isLoopbackHostHeader,
  presentedBridgeSecret,
  secretsMatch,
  bridgeCorsHeaders,
};
