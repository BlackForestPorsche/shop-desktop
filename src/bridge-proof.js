"use strict";

/**
 * Proof that both ends of a call on 127.0.0.1 know the machine secret, without sending it.
 * Another program can take the port while Tools is closed, so Desk checks Tools first.
 *
 * GET /v1/hello?nonce=<hex>        -> { ok, v: 1, instance, proof }
 * X-Blackforest-Bridge-Auth        -> "v1 <instance> <time> <nonce> <mac>" on every request
 * X-Blackforest-Bridge-Proof       -> mac of the reply
 *
 * Every mac names its purpose and the address, so none can be used for another purpose
 * or passed on to another port. `instance` changes with every start: a request that an
 * impostor caught is worth nothing once Tools has the port back.
 * Same format in bridge_proof.rs (Tauri) and lot-names.js (Desk).
 */

const crypto = require("node:crypto");

const PATH_HELLO = "/v1/hello";
const AUTH_HEADER = "x-blackforest-bridge-auth";
const PROOF_HEADER = "X-Blackforest-Bridge-Proof";
const MAX_AGE_MS = 60_000;
const MAX_NONCES = 5_000;
const NONCE = /^[0-9a-f]{32,64}$/;

/**
 * Last step of the change: true refuses the secret itself and hides who is signed in on
 * /health. Turn it on when every desk has a Desk extension that uses the proof.
 */
const REQUIRE_PROOF = false;

function proofRequired(env = process.env) {
  const value = String(env.BF_BRIDGE_STRICT || "").trim();
  return value ? value === "1" : REQUIRE_PROOF;
}

function mac(secret, lines) {
  return crypto.createHmac("sha256", secret).update(lines.join("\n")).digest("hex");
}

function sha256(text) {
  return crypto.createHash("sha256").update(text).digest("hex");
}

function sameText(a, b) {
  const left = Buffer.from(String(a));
  const right = Buffer.from(String(b));
  return left.length === right.length && crypto.timingSafeEqual(left, right);
}

/** `127.0.0.1:8788`, from the connection itself and not from the Host header. */
function socketAddress(socket) {
  const ip = String(socket.localAddress || "");
  return `${ip.includes(":") ? `[${ip}]` : ip}:${socket.localPort}`;
}

function createBridgeProof(
  secret,
  { now = Date.now, instance = crypto.randomBytes(16).toString("hex") } = {},
) {
  const used = new Map();

  function hello(address, nonce) {
    if (!secret || !NONCE.test(String(nonce))) {
      return null;
    }
    return { ok: true, v: 1, instance, proof: mac(secret, ["bf-bridge-1", "hello", address, nonce, instance]) };
  }

  /** The nonce of a request that is genuine, recent and new; otherwise "". */
  function accept({ header, address, method, target, body }) {
    const [version, forInstance, time, nonce, presented, ...rest] = String(header || "").split(" ");
    if (!secret || version !== "v1" || rest.length || forInstance !== instance || !NONCE.test(String(nonce))) {
      return "";
    }
    const at = now();
    if (!/^\d{1,15}$/.test(time) || Math.abs(at - Number(time)) > MAX_AGE_MS) {
      return "";
    }
    const expected = mac(secret, ["bf-bridge-1", "request", address, instance, time, nonce, method, target, sha256(body)]);
    if (!sameText(presented, expected)) {
      return "";
    }
    // Both directions: a clock set back must not leave entries that never age out.
    for (const [old, seen] of used) {
      if (Math.abs(at - seen) > 2 * MAX_AGE_MS) used.delete(old);
    }
    if (used.has(nonce) || used.size >= MAX_NONCES) {
      return "";
    }
    used.set(nonce, at);
    return nonce;
  }

  function reply({ address, nonce, status, body }) {
    return mac(secret, ["bf-bridge-1", "reply", address, instance, nonce, String(status), sha256(body)]);
  }

  return { instance, hello, accept, reply };
}

/** What a Labels server of this person answers to GET /api/prove (labels/shared/bridge-secret.mjs). */
function labelsProof(secret, address, nonce) {
  return mac(secret, ["bf-labels-1", "hello", address, nonce]);
}

module.exports = {
  PATH_HELLO,
  AUTH_HEADER,
  PROOF_HEADER,
  proofRequired,
  socketAddress,
  createBridgeProof,
  labelsProof,
  sameText,
};
