"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { startDeskSessionBridge, PATH_SESSION } = require("../src/desk-session-bridge");
const {
  allowedCorsOrigin,
  bridgeSecretPath,
  deskExtensionOrigins,
  ensureBridgeSecret,
  isLoopbackHostHeader,
  DESK_CHROME_WEBSTORE_ID,
  DESK_GECKO_ID,
  SECRET_FILE_NAME,
} = require("../src/desk-bridge-auth");

const DESK_ORIGIN = `chrome-extension://${DESK_CHROME_WEBSTORE_ID}`;
const DESK_FIREFOX_UUID = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

const TEST_BRIDGE_SECRET = "test-bridge-secret-value-not-for-production";
const SESSION = {
  token: "desk-tok",
  expiresAt: "2099-01-01T00:00:00.000Z",
  person: "logan",
  role: "desk",
};

function request(port, { method = "GET", path: reqPath = PATH_SESSION, headers = {} } = {}) {
  return new Promise((resolve, reject) => {
    const req = http.request(
      {
        hostname: "127.0.0.1",
        port,
        path: reqPath,
        method,
        headers,
      },
      (res) => {
        const chunks = [];
        res.on("data", (chunk) => chunks.push(chunk));
        res.on("end", () => {
          const text = Buffer.concat(chunks).toString("utf8");
          let body = null;
          try {
            body = text ? JSON.parse(text) : null;
          } catch {
            body = text;
          }
          resolve({ status: res.statusCode, headers: res.headers, body, text });
        });
      },
    );
    req.on("error", reject);
    req.end();
  });
}

async function withBridge(run, opts = {}) {
  const bridge = startDeskSessionBridge({
    port: 0,
    bridgeSecret: TEST_BRIDGE_SECRET,
    readSession: () => SESSION,
    peekSession: () => SESSION,
    ...opts,
  });
  await bridge.ready;
  const { port } = bridge.server.address();
  try {
    await run(port);
  } finally {
    await bridge.close();
  }
}

test("GET /v1/widget-session without the local secret does not return the token", async () => {
  await withBridge(async (port) => {
    const res = await request(port, {
      headers: { origin: "https://evil.example" },
    });
    assert.equal(res.status, 401);
    assert.equal(res.body.error, "unauthorized");
    assert.equal(res.body.token, undefined);
    assert.equal(res.text.includes(SESSION.token), false);
    assert.notEqual(res.headers["access-control-allow-origin"], "*");
    assert.equal(res.headers["access-control-allow-origin"], undefined);
  });
});

test("GET /v1/widget-session with the local secret returns the session to an allowed caller", async () => {
  await withBridge(async (port) => {
    const res = await request(port, {
      headers: {
        origin: DESK_ORIGIN,
        "x-blackforest-bridge-secret": TEST_BRIDGE_SECRET,
      },
    });
    assert.equal(res.status, 200);
    assert.equal(res.body.ok, true);
    assert.equal(typeof res.body.token, "string");
    assert.equal(res.body.token.length > 0, true);
    assert.equal(res.headers["access-control-allow-origin"], DESK_ORIGIN);
  });
});

test("Desk extension origin can import the session without the local secret", async () => {
  await withBridge(async (port) => {
    const res = await request(port, {
      headers: { origin: DESK_ORIGIN },
    });
    assert.equal(res.status, 200);
    assert.equal(res.body.ok, true);
    assert.equal(typeof res.body.token, "string");
    assert.equal(res.body.token.length > 0, true);
    assert.equal(res.headers["access-control-allow-origin"], DESK_ORIGIN);
    assert.notEqual(res.headers["access-control-allow-origin"], "*");
  });
});

test("this profile's Firefox Desk origin can import the session without the local secret", async () => {
  const firefoxOrigin = `moz-extension://${DESK_FIREFOX_UUID}`;
  await withBridge(
    async (port) => {
      const res = await request(port, { headers: { origin: firefoxOrigin } });
      assert.equal(res.status, 200);
      assert.equal(res.body.ok, true);
      assert.equal(typeof res.body.token, "string");
      assert.equal(res.headers["access-control-allow-origin"], firefoxOrigin);
    },
    { deskExtensionOrigins: [firefoxOrigin] },
  );
});

test("a website origin cannot import the session without the local secret", async () => {
  await withBridge(async (port) => {
    const res = await request(port, {
      headers: { origin: "https://evil.example" },
    });
    assert.equal(res.status, 401);
    assert.equal(res.body.error, "unauthorized");
    assert.equal(res.body.token, undefined);
    assert.equal(res.headers["access-control-allow-origin"], undefined);
    assert.notEqual(res.headers["access-control-allow-origin"], "*");
  });
});

test("an unpinned extension origin and a missing Origin still need the local secret", async () => {
  await withBridge(async (port) => {
    const other = await request(port, {
      headers: { origin: "chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef" },
    });
    assert.equal(other.status, 401);
    assert.equal(other.body.token, undefined);
    assert.equal(other.headers["access-control-allow-origin"], undefined);

    const missing = await request(port);
    assert.equal(missing.status, 401);
    assert.equal(missing.body.token, undefined);
  });
});

test("shop origin is echoed and a foreign origin is not", async () => {
  await withBridge(async (port) => {
    const shop = await request(port, {
      path: "/health",
      headers: { origin: "https://shop.blackforestautomotive.com" },
    });
    assert.equal(shop.status, 200);
    assert.equal(shop.headers["access-control-allow-origin"], "https://shop.blackforestautomotive.com");

    const foreign = await request(port, {
      path: "/health",
      headers: { origin: "https://evil.example" },
    });
    assert.equal(foreign.status, 200);
    assert.equal(foreign.headers["access-control-allow-origin"], undefined);
    assert.notEqual(foreign.headers["access-control-allow-origin"], "*");
  });
});

test("DNS-rebinding Host header is rejected before the session is read", async () => {
  await withBridge(async (port) => {
    const res = await request(port, {
      headers: {
        host: "evil.example",
        origin: "https://evil.example",
        "x-blackforest-bridge-secret": TEST_BRIDGE_SECRET,
      },
    });
    assert.equal(res.status, 403);
    assert.equal(res.body.error, "forbidden_host");
    assert.equal(res.body.token, undefined);
    assert.equal(res.text.includes(SESSION.token), false);
  });
});

test("loopback Host headers are accepted and lookalike hosts are not", () => {
  assert.equal(isLoopbackHostHeader("127.0.0.1:8788"), true);
  assert.equal(isLoopbackHostHeader("localhost:8788"), true);
  assert.equal(isLoopbackHostHeader("[::1]:8788"), true);
  assert.equal(isLoopbackHostHeader("evil.example:8788"), false);
  assert.equal(isLoopbackHostHeader("127.0.0.1.evil.example"), false);
  assert.equal(isLoopbackHostHeader(""), false);
});

test("CORS allowlist is the shop origin and the pinned Desk extension origin", () => {
  const deskOrigins = new Set([DESK_ORIGIN]);
  assert.equal(
    allowedCorsOrigin("https://shop.blackforestautomotive.com", deskOrigins),
    "https://shop.blackforestautomotive.com",
  );
  assert.equal(allowedCorsOrigin(DESK_ORIGIN, deskOrigins), DESK_ORIGIN);
  assert.equal(
    allowedCorsOrigin("chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef", deskOrigins),
    "",
  );
  assert.equal(allowedCorsOrigin("https://evil.example", deskOrigins), "");
  assert.equal(allowedCorsOrigin("*", deskOrigins), "");
});

test("Desk origins are the Chrome Web Store id and this profile's Firefox Desk UUID", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bf-desk-origin-"));
  const profile = path.join(home, ".mozilla", "firefox", "desk.default");
  fs.mkdirSync(profile, { recursive: true });
  const uuids = JSON.stringify({ [DESK_GECKO_ID]: DESK_FIREFOX_UUID });
  fs.writeFileSync(
    path.join(profile, "prefs.js"),
    `user_pref("extensions.webextensions.uuids", ${JSON.stringify(uuids)});\n`,
  );
  fs.writeFileSync(
    path.join(profile, "extensions.json"),
    JSON.stringify({ addons: [{ id: DESK_GECKO_ID, active: true }] }),
  );
  try {
    const origins = deskExtensionOrigins({ HOME: home }, "linux", home);
    assert.equal(origins.has(DESK_ORIGIN), true);
    assert.equal(origins.has(`moz-extension://${DESK_FIREFOX_UUID}`), true);
    assert.equal(origins.has("moz-extension://11111111-2222-3333-4444-555555555555"), false);
    assert.equal(origins.has("chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef"), false);
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("bridge secret is generated on this machine and reused", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "bf-bridge-secret-"));
  const env = { ...process.env, XDG_DATA_HOME: dir, LOCALAPPDATA: dir };
  try {
    const first = ensureBridgeSecret(env, "linux");
    const second = ensureBridgeSecret(env, "linux");
    assert.equal(first, second);
    assert.equal(first.length, 64);
    assert.match(first, /^[0-9a-f]+$/);
    const file = bridgeSecretPath(env, "linux");
    assert.equal(path.basename(file), SECRET_FILE_NAME);
    assert.equal(fs.readFileSync(file, "utf8").trim(), first);
    if (process.platform !== "win32") {
      assert.equal(fs.statSync(file).mode & 0o777, 0o600);
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
