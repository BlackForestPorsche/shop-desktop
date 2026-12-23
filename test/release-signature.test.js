"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { RELEASE_PUBLIC_KEY, signatureIsValid, requireSignature } = require("../src/release-signature");
const { downloadAndRunSetup } = require("../src/shell-update");

test("Ed25519 signatures are checked (RFC 8032, test 2)", () => {
  const spki = (key) => Buffer.from(`302a300506032b6570032100${key}`, "hex").toString("base64");
  const key = spki("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
  const signature = Buffer.from(
    "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da" +
      "085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
    "hex",
  ).toString("base64");
  assert.equal(signatureIsValid("r", signature, key), true);
  assert.equal(signatureIsValid("s", signature, key), false);
  assert.equal(signatureIsValid("r", "", key), false);
});

test("nothing is checked until the owner sets a key, and a broken key lets nothing through", async () => {
  assert.equal(RELEASE_PUBLIC_KEY, "", "remove this line when the owner sets the key");
  await requireSignature("no-such-file", "x");
  await assert.rejects(requireSignature("no-such-file", "x", { publicKey: "typo" }), /not signed/);
});

test("Setup starts only when it is signed", async () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "bf-setup-sig-"));
  const url = "https://example.invalid/releases/download/windows-1/Black.Forest.Tools-Setup.exe";
  const started = [];
  const run = (extra) =>
    downloadAndRunSetup(url, {
      tmpDir,
      download: async (from, file) => fs.writeFileSync(file, from.endsWith(".sig") ? "good" : "x".repeat(2000)),
      spawnDetached: (file) => started.push(file),
      ...extra,
    });
  const isValid = (text, signature) => signature === "good" && text.includes("\nBlack.Forest.Tools-Setup.exe\n");
  await run({ publicKey: "key", isValid });
  await run({});
  assert.equal(started.length, 2);
  for (const file of fs.readdirSync(tmpDir)) fs.rmSync(path.join(tmpDir, file));
  await assert.rejects(run({ publicKey: "key", isValid: () => false }), /not signed by Black Forest/);
  assert.equal(started.length, 2);
  assert.deepEqual(fs.readdirSync(tmpDir), []);
});
