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

test("Labels only listens on this computer, whatever LABELS_HOST says", async () => {
  const { labelsHost } = await loadBind();
  assert.equal(labelsHost({}), "127.0.0.1");
  assert.equal(labelsHost({ LABELS_HOST: "localhost" }), "127.0.0.1");
  assert.equal(labelsHost({ LABELS_HOST: "::1" }), "::1");
  for (const network of ["0.0.0.0", "::", "192.168.1.5", "shop-pc"]) {
    assert.equal(labelsHost({ LABELS_HOST: network }), "127.0.0.1", network);
  }
});

test("isLocalClient needs a loopback Host as well as a loopback client", async () => {
  const file = path.join(__dirname, "..", "labels", "shared", "desk-update.mjs");
  const { isLocalClient } = await import(pathToFileURL(file).href);
  const req = (remoteAddress, host) => ({ socket: { remoteAddress }, headers: { host } });
  assert.equal(isLocalClient(req("::ffff:127.0.0.1", "localhost:8080")), true);
  assert.equal(isLocalClient(req("::1", "[::1]:8080")), true);
  assert.equal(isLocalClient(req("127.0.0.1", "evil.example:8080")), false);
  assert.equal(isLocalClient(req("192.168.1.9", "127.0.0.1:8080")), false);
});

test("the installed Desk list is cached, with one early re-read per second for an unknown extension", async () => {
  const file = path.join(__dirname, "..", "labels", "shared", "desk-origins.mjs");
  const { cachedDeskOriginCheck } = await import(pathToFileURL(file).href);
  let reads = 0;
  let clock = 0;
  let installed = new Set([DESK]);
  const check = cachedDeskOriginCheck({
    read: () => {
      reads += 1;
      return installed;
    },
    now: () => clock,
  });
  for (const origin of ["", "https://evil.example", "http://127.0.0.1:8080"]) assert.equal(check(origin), false);
  assert.equal(reads, 0, "only extension origins read the profiles");
  for (let i = 0; i < 50; i += 1) assert.equal(check(DESK), true);
  for (let i = 0; i < 50; i += 1) assert.equal(check(OTHER_CHROME), false);
  assert.equal(reads, 1);
  installed = new Set([OTHER_FIREFOX]);
  clock = 1_000;
  assert.equal(check(OTHER_FIREFOX), true, "a Desk installed a moment ago works");
  assert.equal(reads, 2);
  assert.equal(check(DESK), false);
});
