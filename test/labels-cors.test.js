"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { pathToFileURL } = require("node:url");
const path = require("node:path");

async function loadCors() {
  const file = path.join(__dirname, "..", "labels", "shared", "cors.mjs");
  return import(pathToFileURL(file).href);
}

async function loadBind() {
  const file = path.join(__dirname, "..", "labels", "shared", "bind.mjs");
  return import(pathToFileURL(file).href);
}

const SHOP = "https://shop.blackforestautomotive.com";
const DESK = "chrome-extension://dghgdpkokecjeffbkghjahhhipdhlnkk";
const OTHER_CHROME = "chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef";
const OTHER_FIREFOX = "moz-extension://11111111-2222-3333-4444-555555555555";
const DESK_ORIGINS = new Set([DESK, "moz-extension://aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"]);

test("www shop origin may use Labels editor APIs", async () => {
  const { corsAllowed } = await loadCors();
  const q = new URLSearchParams();
  assert.equal(corsAllowed("https://www.shop.blackforestautomotive.com", "POST", "/api/print", q), true);
});

test("shop origin may use Labels editor APIs", async () => {
  const { corsAllowed } = await loadCors();
  const q = new URLSearchParams();
  assert.equal(corsAllowed(SHOP, "GET", "/api/printer", q), true);
  assert.equal(corsAllowed(SHOP, "GET", "/api/qr", q), true);
  assert.equal(corsAllowed(SHOP, "GET", "/api/labels", q), true);
  assert.equal(corsAllowed(SHOP, "PUT", "/api/labels", q), true);
  assert.equal(corsAllowed(SHOP, "POST", "/api/print", q), true);
  assert.equal(corsAllowed(SHOP, "OPTIONS", "/api/print", q), true);
});

test("Create RO real print stays off the shop origin", async () => {
  const { corsAllowed } = await loadCors();
  const dry = new URLSearchParams({ dryRun: "1" });
  const live = new URLSearchParams();
  assert.equal(corsAllowed(SHOP, "POST", "/api/print-ro", dry), true);
  assert.equal(corsAllowed(SHOP, "POST", "/api/print-ro", live), false);
  assert.equal(corsAllowed("https://evil.example", "GET", "/api/printer", live), false);
});

test("only a pinned Desk origin may live-print Create RO", async () => {
  const { corsAllowed, isDeskExtensionOrigin } = await loadCors();
  const live = new URLSearchParams();
  assert.equal(isDeskExtensionOrigin(DESK, DESK_ORIGINS), true);
  assert.equal(isDeskExtensionOrigin(OTHER_CHROME, DESK_ORIGINS), false);
  assert.equal(isDeskExtensionOrigin(OTHER_FIREFOX, DESK_ORIGINS), false);
  assert.equal(corsAllowed(DESK, "POST", "/api/print-ro", live, process.env, DESK_ORIGINS), true);
  assert.equal(
    corsAllowed(
      "moz-extension://aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
      "POST",
      "/api/print-ro",
      live,
      process.env,
      DESK_ORIGINS,
    ),
    true,
  );
  assert.equal(corsAllowed(OTHER_CHROME, "POST", "/api/print-ro", live, process.env, DESK_ORIGINS), false);
  assert.equal(corsAllowed(OTHER_FIREFOX, "POST", "/api/print-ro", live, process.env, DESK_ORIGINS), false);
  assert.equal(corsAllowed(DESK, "OPTIONS", "/api/print-ro", live, process.env, DESK_ORIGINS), true);
  assert.equal(corsAllowed(DESK, "POST", "/api/print", live, process.env, DESK_ORIGINS), false);
  assert.equal(corsAllowed(DESK, "GET", "/api/printer", live, process.env, DESK_ORIGINS), false);
  assert.equal(corsAllowed("https://manageonline.alldata.com", "POST", "/api/print-ro", live), false);
});

test("print and label save refuse a missing Origin", async () => {
  const { writeOriginAllowed } = await loadCors();
  const live = new URLSearchParams();
  assert.equal(writeOriginAllowed("", "POST", "/api/print", live), false);
  assert.equal(writeOriginAllowed("", "PUT", "/api/labels", live), false);
  assert.equal(writeOriginAllowed("", "POST", "/api/print-ro", live), false);
  assert.equal(writeOriginAllowed(SHOP, "POST", "/api/print", live), true);
  assert.equal(writeOriginAllowed(SHOP, "PUT", "/api/labels", live), true);
  assert.equal(writeOriginAllowed(DESK, "POST", "/api/print-ro", live, process.env, DESK_ORIGINS), true);
  assert.equal(writeOriginAllowed(OTHER_CHROME, "POST", "/api/print-ro", live, process.env, DESK_ORIGINS), false);
  assert.equal(writeOriginAllowed("http://127.0.0.1:8080", "POST", "/api/print", live), true);
  assert.equal(writeOriginAllowed("http://127.0.0.1:8080", "PUT", "/api/labels", live), true);
});

test("Labels binds loopback unless LABELS_HOST is set", async () => {
  const { labelsHost } = await loadBind();
  assert.equal(labelsHost({}), "127.0.0.1");
  assert.equal(labelsHost({ LABELS_HOST: "" }), "127.0.0.1");
  assert.equal(labelsHost({ LABELS_HOST: "0.0.0.0" }), "0.0.0.0");
});
