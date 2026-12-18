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
  ensureBridgeSecret,
  isLoopbackHostHeader,
  SECRET_FILE_NAME,
} = require("../src/desk-bridge-auth");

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
        origin: "moz-extension://11111111-2222-3333-4444-555555555555",
        "x-blackforest-bridge-secret": TEST_BRIDGE_SECRET,
      },
    });
    assert.equal(res.status, 200);
    assert.equal(res.body.token, SESSION.token);
    assert.equal(
      res.headers["access-control-allow-origin"],
      "moz-extension://11111111-2222-3333-4444-555555555555",
    );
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

test("CORS allowlist is the shop origin and Desk extension origins", () => {
  assert.equal(
    allowedCorsOrigin("https://shop.blackforestautomotive.com"),
    "https://shop.blackforestautomotive.com",
  );
  assert.equal(
    allowedCorsOrigin("chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef"),
    "chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef",
  );
  assert.equal(allowedCorsOrigin("https://evil.example"), "");
  assert.equal(allowedCorsOrigin("*"), "");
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
