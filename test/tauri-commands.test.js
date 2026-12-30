"use strict";

// Tauri denies a command that build.rs or capabilities/shop.json forgets, and it does so
// only at run time. Compare the lists here.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const root = path.join(__dirname, "..", "apps", "tools-tauri");
const read = (file) => fs.readFileSync(path.join(root, file), "utf8");
const names = (text, pattern) => [...text.matchAll(pattern)].map((m) => m[1]).sort();

const lib = read("src-tauri/src/lib.rs");
const handler = /generate_handler!\[([\s\S]*?)\]/.exec(lib)[1];
const registered = names(handler, /(\w+),/g);

test("build.rs declares every registered command", () => {
  assert.deepEqual(names(read("src-tauri/build.rs"), /^\s+"(\w+)",/gm), registered);
});

test("only the shop page is granted commands, and exactly those it calls", () => {
  const capability = JSON.parse(read("src-tauri/capabilities/shop.json"));
  assert.deepEqual(capability.remote.urls, ["https://shop.blackforestautomotive.com"]);
  const scripts = read("src-tauri/src/inject.js") + read("scripts/pirate-entry.cjs");
  const called = [...new Set(names(scripts, /emit\("(\w+)"/g))].sort();
  const granted = capability.permissions.map((p) => p.replace(/^allow-/, "").replaceAll("-", "_")).sort();
  assert.deepEqual(granted, called);
});

test("every command checks which page is calling", () => {
  for (const name of registered) {
    const body = new RegExp(`fn ${name}\\([\\s\\S]*?\\n\\}`).exec(lib)[0];
    assert.match(body, /require_shop_origin\(&win\)\?;/, name);
  }
});
