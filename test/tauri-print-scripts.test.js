"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");

const ROOT = path.join(__dirname, "..");

// The Tauri app carries copies: it runs without Node.
test("the Tauri app prints with the same Windows scripts", async () => {
  const winprint = await import(pathToFileURL(path.join(ROOT, "labels", "shared", "winprint.mjs")).href);
  const assets = path.join(ROOT, "apps", "tools-tauri", "src-tauri", "assets");
  for (const [file, script] of [
    ["print-native.ps1", winprint.NATIVE_PRINT_SCRIPT],
    ["print-to.ps1", winprint.PRINTTO_SCRIPT],
    ["list-printers.ps1", winprint.LIST_PRINTERS_SCRIPT],
  ]) {
    const copy = fs.readFileSync(path.join(assets, file), "utf8").replace(/\r\n/g, "\n");
    assert.equal(copy, script.trimStart(), file);
  }
});
