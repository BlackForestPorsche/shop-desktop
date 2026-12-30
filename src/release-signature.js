"use strict";

/**
 * Tools starts an installer it downloaded only when the owner signed it, once a public key
 * is set here. The key pair is not in this repo: see apps/tools-tauri/SIGNING.md.
 *
 * `<asset>.sig` next to each asset holds the base64 Ed25519 signature of these lines:
 *   blackforest-tools-installer-v1
 *   <asset name>
 *   <sha256 of the file in hex>
 */

const crypto = require("node:crypto");
const fs = require("node:fs");

/** Base64 of the public key (SPKI, DER). Empty: signatures are not checked yet. */
const RELEASE_PUBLIC_KEY = "";

function signatureIsValid(text, signature, publicKey) {
  const key = crypto.createPublicKey({ key: Buffer.from(publicKey, "base64"), format: "der", type: "spki" });
  return key.asymmetricKeyType === "ed25519" && crypto.verify(null, Buffer.from(text), key, Buffer.from(signature, "base64"));
}

async function fileSha256(file) {
  const hash = crypto.createHash("sha256");
  for await (const chunk of fs.createReadStream(file)) {
    hash.update(chunk);
  }
  return hash.digest("hex");
}

/** Throws unless `<file>.sig` says that `file` is the owner's `name`. Does nothing without a key. */
async function requireSignature(file, name, { publicKey = RELEASE_PUBLIC_KEY, isValid = signatureIsValid } = {}) {
  if (!publicKey) {
    return;
  }
  let valid = false;
  try {
    const signature = fs.readFileSync(`${file}.sig`, "utf8").trim();
    valid = isValid(`blackforest-tools-installer-v1\n${name}\n${await fileSha256(file)}\n`, signature, publicKey);
  } catch {
    // No signature, or not one.
  }
  if (!valid) {
    throw new Error("The download is not signed by Black Forest, so it was not started. Try again later.");
  }
}

/**
 * Download `url` to `dest`, with its signature when one is needed. Leaves nothing behind
 * when that fails: a later start must not find half a file, or a wrong one.
 */
async function downloadSigned(url, dest, { download, publicKey = RELEASE_PUBLIC_KEY, isValid } = {}) {
  try {
    await download(url, dest);
    if (publicKey) {
      await download(`${url}.sig`, `${dest}.sig`);
    }
    await requireSignature(dest, decodeURIComponent(new URL(url).pathname.split("/").pop()), { publicKey, isValid });
  } catch (error) {
    removeDownload(dest);
    throw error;
  }
}

function removeDownload(dest) {
  for (const file of [dest, `${dest}.sig`]) {
    fs.rmSync(file, { force: true });
  }
}

module.exports = { RELEASE_PUBLIC_KEY, signatureIsValid, requireSignature, downloadSigned, removeDownload };
