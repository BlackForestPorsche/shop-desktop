"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const {
  bridgeHost,
  bridgePort,
  startDeskSessionBridge,
  DEFAULT_PORT,
  PATH_SESSION,
  PATH_LOCK,
  PATH_FOLLOW,
} = require("../src/desk-session-bridge");

const TEST_BRIDGE_SECRET = "test-bridge-secret-value-not-for-production";
const SESSION_AUTH = { "X-Blackforest-Bridge-Secret": TEST_BRIDGE_SECRET };

function startBridge(opts = {}) {
  return startDeskSessionBridge({ bridgeSecret: TEST_BRIDGE_SECRET, requireProof: false, ...opts });
}

test("loopback bridge answers on ::1 and allows private-network preflight", async () => {
  const bridge = startBridge({
    port: 0,
    readSession: () => null,
    peekSession: () => null,
  });
  await bridge.ready;
  const { port } = bridge.server.address();
  try {
    const health = await fetch(`http://127.0.0.1:${port}/health`);
    assert.equal(health.status, 200);
    assert.equal(health.headers.get("access-control-allow-private-network"), "true");
    const preflight = await fetch(`http://127.0.0.1:${port}/v1/widget-session`, {
      method: "OPTIONS",
      headers: {
        origin: "https://shop.blackforestautomotive.com",
        "access-control-request-private-network": "true",
        "access-control-request-headers": "x-blackforest-bridge-secret",
      },
    });
    assert.equal(preflight.status, 204);
    assert.equal(preflight.headers.get("access-control-allow-private-network"), "true");
    assert.equal(
      preflight.headers.get("access-control-allow-origin"),
      "https://shop.blackforestautomotive.com",
    );
    assert.notEqual(preflight.headers.get("access-control-allow-origin"), "*");
    try {
      const v6 = await fetch(`http://[::1]:${port}/health`);
      assert.equal(v6.status, 200);
      const body = await v6.json();
      assert.equal(body.ok, true);
      assert.equal(body.service, "blackforest-tools-desk-bridge");
    } catch (error) {
      if (error && (error.code === "ECONNREFUSED" || error.cause?.code === "ECONNREFUSED")) {
        return;
      }
      throw error;
    }
  } finally {
    await bridge.close();
  }
});

test("bridgeHost refuses non-loopback binds", () => {
  assert.equal(bridgeHost({ BLACKFOREST_DESK_BRIDGE_HOST: "0.0.0.0" }), "127.0.0.1");
  assert.equal(bridgeHost({ BLACKFOREST_DESK_BRIDGE_HOST: "127.0.0.1" }), "127.0.0.1");
});

test("bridgePort reads env with fallback", () => {
  assert.equal(bridgePort({}), DEFAULT_PORT);
  assert.equal(bridgePort({ BLACKFOREST_DESK_BRIDGE_PORT: "8799" }), 8799);
  assert.equal(bridgePort({ BLACKFOREST_DESK_BRIDGE_PORT: "nope" }), DEFAULT_PORT);
});

test("GET /v1/widget-session returns token when session exists", async () => {
  const bridge = startBridge({
    port: 0,
    readSession: () => ({
      token: "desk-tok",
      expiresAt: "2099-01-01T00:00:00.000Z",
      person: "logan",
      role: "desk",
    }),
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const health = await fetch(`http://127.0.0.1:${port}/health`);
    assert.equal(health.status, 200);
    const healthBody = await health.json();
    assert.equal(healthBody.hasSession, true);
    assert.equal(healthBody.person, "logan");

    const res = await fetch(`http://127.0.0.1:${port}${PATH_SESSION}`, { headers: SESSION_AUTH });
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.ok, true);
    assert.equal(body.token, "desk-tok");
    assert.equal(body.person, "logan");
    assert.equal(body.source, "blackforest-tools");
  } finally {
    await bridge.close();
  }
});

test("GET /v1/widget-session is 404 without session", async () => {
  const bridge = startBridge({
    port: 0,
    readSession: () => null,
    peekSession: () => null,
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const res = await fetch(`http://127.0.0.1:${port}${PATH_SESSION}`, { headers: SESSION_AUTH });
    assert.equal(res.status, 404);
    const body = await res.json();
    assert.equal(body.error, "no_session");
    assert.equal(body.hint, "bridge_up_no_session");
    assert.equal(body.sessionExpired, false);
  } finally {
    await bridge.close();
  }
});

test("GET /health re-mints an expired session before telling Desk Tools is signed out", async () => {
  let live = null;
  const bridge = startBridge({
    port: 0,
    readSession: () => live,
    peekSession: () =>
      live || { token: "stale", expiresAt: "2000-01-01T00:00:00.000Z", person: "logan" },
    onSessionMiss: async () => {
      live = { token: "fresh", expiresAt: "2099-01-01T00:00:00.000Z", person: "logan" };
    },
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const health = await (await fetch(`http://127.0.0.1:${port}/health`)).json();
    assert.equal(health.hasSession, true);
    assert.equal(health.hint, "session_ready");
  } finally {
    await bridge.close();
  }
});

test("GET /health still reports expired when the re-mint cannot recover", async () => {
  const bridge = startBridge({
    port: 0,
    readSession: () => null,
    peekSession: () => ({ token: "stale", expiresAt: "2000-01-01T00:00:00.000Z" }),
    onSessionMiss: async () => ({ ok: false, reason: "spa_on_unlock" }),
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const health = await (await fetch(`http://127.0.0.1:${port}/health`)).json();
    assert.equal(health.hasSession, false);
    assert.equal(health.hint, "bridge_up_session_expired");
  } finally {
    await bridge.close();
  }
});

test("GET /v1/widget-session reports expired and refreshes via onSessionMiss", async () => {
  let live = null;
  let missCalls = 0;
  const bridge = startBridge({
    port: 0,
    readSession: () => live,
    peekSession: () =>
      live
        ? live
        : {
            token: "stale",
            expiresAt: "2000-01-01T00:00:00.000Z",
            person: "logan",
          },
    onSessionMiss: async ({ sessionExpired }) => {
      missCalls += 1;
      assert.equal(sessionExpired, true);
      live = {
        token: "fresh",
        expiresAt: "2099-01-01T00:00:00.000Z",
        person: "logan",
        role: "desk",
      };
    },
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const res = await fetch(`http://127.0.0.1:${port}${PATH_SESSION}`, { headers: SESSION_AUTH });
    assert.equal(res.status, 200);
    assert.equal(missCalls, 1);
    const body = await res.json();
    assert.equal(body.token, "fresh");
  } finally {
    await bridge.close();
  }
});

test("POST /v1/widget-session publishes token into shared store", async () => {
  let written = null;
  let published = null;
  const bridge = startBridge({
    port: 0,
    readSession: () => written,
    writeSession: (session) => {
      written = session;
    },
    onPublished: (session) => {
      published = session;
    },
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const res = await fetch(`http://127.0.0.1:${port}${PATH_SESSION}`, {
      method: "POST",
      headers: { "content-type": "application/json", ...SESSION_AUTH },
      body: JSON.stringify({
        widgetToken: "from-desk",
        widgetExpiresAt: "2099-01-01T00:00:00.000Z",
        person: "Logan",
        role: "desk",
      }),
    });
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.ok, true);
    assert.equal(body.person, "logan");
    assert.equal(written.token, "from-desk");
    assert.equal(published.token, "from-desk");

    const got = await fetch(`http://127.0.0.1:${port}${PATH_SESSION}`, { headers: SESSION_AUTH });
    assert.equal(got.status, 200);
    assert.equal((await got.json()).token, "from-desk");
  } finally {
    await bridge.close();
  }
});

test("DELETE /v1/widget-session calls onLock with live session", async () => {
  let written = {
    token: "live",
    expiresAt: "2099-01-01T00:00:00.000Z",
    person: "logan",
  };
  let lockCalls = 0;
  let seenToken = "";
  const bridge = startBridge({
    port: 0,
    readSession: () => written,
    clearSession: () => {
      written = null;
    },
    onLock: async ({ source, session }) => {
      lockCalls += 1;
      assert.equal(source, "delete-session");
      seenToken = session && session.token ? session.token : "";
      written = null;
    },
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const res = await fetch(`http://127.0.0.1:${port}${PATH_SESSION}`, {
      method: "DELETE",
      headers: SESSION_AUTH,
    });
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.ok, true);
    assert.equal(body.locked, true);
    assert.equal(body.hadSession, true);
    assert.equal(lockCalls, 1);
    assert.equal(seenToken, "live");
    assert.equal(written, null);

    const health = await (await fetch(`http://127.0.0.1:${port}/health`)).json();
    assert.equal(health.hasSession, false);
  } finally {
    await bridge.close();
  }
});

test("POST /v1/lock locks Tools session via alias", async () => {
  let written = {
    token: "live",
    expiresAt: "2099-01-01T00:00:00.000Z",
    person: "logan",
  };
  let lockSource = "";
  const bridge = startBridge({
    port: 0,
    readSession: () => written,
    clearSession: () => {
      written = null;
    },
    onLock: async ({ source }) => {
      lockSource = source;
      written = null;
    },
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const res = await fetch(`http://127.0.0.1:${port}${PATH_LOCK}`, {
      method: "POST",
      headers: SESSION_AUTH,
    });
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.locked, true);
    assert.equal(lockSource, "v1-lock");
    assert.equal(written, null);
  } finally {
    await bridge.close();
  }
});

test("POST /v1/follow calls onFollow and returns followed", async () => {
  let seen = "";
  const bridge = startBridge({
    port: 0,
    readSession: () => null,
    onFollow: (text) => {
      seen = text;
      return { ok: true, followed: true, reason: "open_job", href: "https://shop.blackforestautomotive.com/job?ro=1042" };
    },
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const res = await fetch(`http://127.0.0.1:${port}${PATH_FOLLOW}`, {
      method: "POST",
      headers: { "content-type": "application/json", ...SESSION_AUTH },
      body: JSON.stringify({ ro: "1042", event: "open" }),
    });
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.ok, true);
    assert.equal(body.followed, true);
    assert.equal(body.reason, "open_job");
    assert.match(body.href, /\/job\?ro=1042/);
    assert.match(seen, /1042/);
  } finally {
    await bridge.close();
  }
});

test("POST /v1/follow without handler is followed:false", async () => {
  const bridge = startBridge({
    port: 0,
    readSession: () => null,
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const res = await fetch(`http://127.0.0.1:${port}${PATH_FOLLOW}`, {
      method: "POST",
      headers: { "content-type": "application/json", ...SESSION_AUTH },
      body: JSON.stringify({ ro: "1042" }),
    });
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.followed, false);
    assert.equal(body.reason, "no_handler");
  } finally {
    await bridge.close();
  }
});

test("DELETE without onLock still clears shared file", async () => {
  let written = {
    token: "live",
    expiresAt: "2099-01-01T00:00:00.000Z",
    person: "logan",
  };
  const bridge = startBridge({
    port: 0,
    readSession: () => written,
    clearSession: () => {
      written = null;
    },
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const { port } = bridge.server.address();
  try {
    const res = await fetch(`http://127.0.0.1:${port}${PATH_SESSION}`, {
      method: "DELETE",
      headers: SESSION_AUTH,
    });
    assert.equal(res.status, 200);
    assert.equal(written, null);
  } finally {
    await bridge.close();
  }
});

test("a locked bridge gives out no session, except a newer unlock", async () => {
  const revoked = { token: "old", expiresAt: "2099-01-01T00:00:00.000Z", person: "logan" };
  let current = revoked;
  let misses = 0;
  const bridge = startBridge({
    port: 0,
    readSession: () => current,
    peekSession: () => current,
    lockInfo: () => ({ locked: true, lockedAt: 1 }),
    acceptPublish: (session) => session.token !== "old",
    onSessionMiss: () => {
      misses += 1;
    },
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  const base = `http://127.0.0.1:${bridge.server.address().port}`;
  try {
    const locked = await fetch(`${base}${PATH_SESSION}`, { headers: SESSION_AUTH });
    assert.equal(locked.status, 404);
    const body = await locked.json();
    assert.equal(body.locked, true);
    assert.equal(body.token, undefined);
    assert.equal((await (await fetch(`${base}/health`)).json()).hasSession, false);
    assert.equal(misses, 0, "a locked desk is not asked for a new session");

    current = { ...revoked, token: "new" };
    assert.equal((await fetch(`${base}${PATH_SESSION}`, { headers: SESSION_AUTH })).status, 200);
  } finally {
    await bridge.close();
  }
});

test("a lock that fails is reported to Desk, and the shared file is still dropped", async () => {
  let cleared = 0;
  const bridge = startBridge({
    port: 0,
    readSession: () => ({ token: "live", expiresAt: "2099-01-01T00:00:00.000Z" }),
    clearSession: () => {
      cleared += 1;
    },
    onLock: async () => {
      throw new Error("file is open");
    },
  });
  await new Promise((resolve, reject) => {
    bridge.server.once("listening", resolve);
    bridge.server.once("error", reject);
  });
  try {
    const res = await fetch(`http://127.0.0.1:${bridge.server.address().port}${PATH_LOCK}`, {
      method: "POST",
      headers: SESSION_AUTH,
    });
    assert.equal(res.status, 500);
    assert.equal((await res.json()).error, "lock_failed");
    assert.equal(cleared, 1);
  } finally {
    await bridge.close();
  }
});
