"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const {
  sessionFilePath,
  sessionDir,
  readSession,
  writeSession,
  clearSession,
  sessionFingerprint,
  extractPersonPin,
  ensureSessionDir,
  exchangeWidgetSession,
  requestFirefoxHandoff,
  extractUnlockWidgetSession,
  peekSession,
  purgeExpiredSession,
  mintWidgetSessionFromGate,
  revokeWidgetSession,
  parseGateSetCookie,
  gateCookieHeader,
  SHOP_BASE,
} = require("../src/shared-session");

function tempEnv() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "bf-shared-session-"));
  return { XDG_DATA_HOME: root, root };
}

test("extractPersonPin reads widget and site unlock shapes", () => {
  assert.deepEqual(
    extractPersonPin(JSON.stringify({ person: "Logan", pin: "1234" })),
    { person: "logan", pin: "1234" },
  );
  assert.deepEqual(
    extractPersonPin(JSON.stringify({ data: { person: "steve", pin: "9999" } })),
    { person: "steve", pin: "9999" },
  );
  assert.equal(extractPersonPin("{"), null);
  assert.equal(extractPersonPin(JSON.stringify({ person: "logan" })), null);
});

test("write/read/clear session uses mode-safe shared path", () => {
  const env = tempEnv();
  const file = sessionFilePath(env);
  assert.equal(file, path.join(env.XDG_DATA_HOME, "blackforest-tools", "widget-session.json"));
  ensureSessionDir(env);
  const dirStat = fs.statSync(sessionDir(env));
  assert.equal(dirStat.mode & 0o777, 0o700);

  writeSession(
    {
      token: "tok",
      expiresAt: "2099-01-01T00:00:00.000Z",
      person: "logan",
      role: "desk",
      loginAt: "2026-10-12T00:00:00.000Z",
    },
    env,
  );
  const fileStat = fs.statSync(file);
  assert.equal(fileStat.mode & 0o777, 0o600);
  const got = readSession(env);
  assert.equal(got.token, "tok");
  assert.equal(got.person, "logan");
  assert.equal(
    sessionFingerprint(got),
    "3:2099-01-01T00:00:00.000Z:logan:desk",
  );
  clearSession(env);
  assert.equal(readSession(env), null);
  fs.rmSync(env.root, { recursive: true, force: true });
});

test("readSession treats expired sessions as missing", () => {
  const env = tempEnv();
  writeSession(
    {
      token: "tok",
      expiresAt: "2000-01-01T00:00:00.000Z",
      person: "logan",
      role: "desk",
    },
    env,
  );
  assert.equal(readSession(env), null);
  assert.equal(peekSession(env)?.person, "logan");
  assert.equal(purgeExpiredSession(env), true);
  assert.equal(peekSession(env), null);
  assert.equal(purgeExpiredSession(env), false);
  fs.rmSync(env.root, { recursive: true, force: true });
});

test("mintWidgetSessionFromGate returns the session and leaves writing to the caller", async () => {
  const env = tempEnv();
  const prev = process.env.XDG_DATA_HOME;
  process.env.XDG_DATA_HOME = env.XDG_DATA_HOME;
  try {
    const next = await mintWidgetSessionFromGate(async (url, init) => {
      assert.equal(url, `${SHOP_BASE}/api/widget/session/from-gate`);
      assert.equal(init.method, "POST");
      return {
        status: 200,
        async json() {
          return {
            token: "from-gate-tok",
            expiresAt: "2099-01-01T00:00:00.000Z",
            person: "Logan",
            role: "desk",
          };
        },
      };
    });
    assert.equal(next.token, "from-gate-tok");
    assert.equal(next.person, "logan");
    assert.equal(readSession(), null, "a lock during the request must win");
  } finally {
    if (prev === undefined) delete process.env.XDG_DATA_HOME;
    else process.env.XDG_DATA_HOME = prev;
    fs.rmSync(env.root, { recursive: true, force: true });
  }
});

test("extractUnlockWidgetSession reads desk unlock widgetToken fields", () => {
  const got = extractUnlockWidgetSession(
    JSON.stringify({
      ok: true,
      person: "Logan",
      role: "desk",
      widgetToken: "wt-1",
      widgetExpiresAt: "2099-01-01T00:00:00.000Z",
    }),
  );
  assert.equal(got.token, "wt-1");
  assert.equal(got.expiresAt, "2099-01-01T00:00:00.000Z");
  assert.equal(got.person, "logan");
  assert.equal(got.role, "desk");
  assert.ok(got.loginAt);
  // Viewers / Dwight: no widgetToken and no token
  assert.equal(
    extractUnlockWidgetSession(JSON.stringify({ ok: true, person: "dwight", role: "viewer" })),
    null,
  );
  // token+expiresAt+person (widget mint / unlock without widgetToken alias)
  const minted = extractUnlockWidgetSession(
    JSON.stringify({
      token: "minted-tok",
      expiresAt: "2099-01-01T00:00:00.000Z",
      person: "logan",
      role: "desk",
    }),
  );
  assert.equal(minted.token, "minted-tok");
  assert.equal(minted.person, "logan");
  // Bare token without person/role/ok — ignore (unrelated API)
  assert.equal(
    extractUnlockWidgetSession(JSON.stringify({ token: "not-enough", expiresAt: "2099-01-01T00:00:00.000Z" })),
    null,
  );
});

test("exchangeWidgetSession posts Bearer and maps contract statuses", async () => {
  const calls = [];
  const fetchImpl = async (url, init) => {
    calls.push({ url, init });
    return {
      status: 200,
      headers: {
        getSetCookie() {
          return [
            "bf_shop_gate=v2.1.logan.desk.abc; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=3600",
          ];
        },
        get() {
          return null;
        },
      },
      async json() {
        return {
          ok: true,
          person: "logan",
          role: "desk",
          expiresAt: "2099-01-01T00:00:00.000Z",
          gateToken: "v2.1.logan.desk.abc",
        };
      },
    };
  };
  const got = await exchangeWidgetSession("tok", fetchImpl);
  assert.equal(calls[0].url, `${SHOP_BASE}/api/widget/session/exchange`);
  assert.equal(calls[0].init.headers.Authorization, "Bearer tok");
  assert.equal(calls[0].init.credentials, "include");
  assert.equal(got.ok, true);
  assert.equal(got.person, "logan");
  assert.equal(got.gateToken, "v2.1.logan.desk.abc");
  assert.equal(got.setCookie.length, 1);

  await assert.rejects(
    () =>
      exchangeWidgetSession("tok", async () => ({
        status: 401,
        headers: { getSetCookie() { return []; }, get() { return null; } },
        async json() {
          return { error: "unauthorized" };
        },
      })),
    (err) => err && err.code === "unauthorized" && err.status === 401,
  );
});

test("exchangeWidgetSession returns gateToken when Set-Cookie headers are invisible", async () => {
  const got = await exchangeWidgetSession("tok", async () => ({
    status: 200,
    headers: {
      getSetCookie() {
        return [];
      },
      get() {
        return null;
      },
    },
    async json() {
      return {
        ok: true,
        person: "logan",
        role: "desk",
        expiresAt: "2099-01-01T00:00:00.000Z",
        gateToken: "v2.gate.only.from.json",
      };
    },
  }));
  assert.equal(got.ok, true);
  assert.equal(got.gateToken, "v2.gate.only.from.json");
  assert.equal(got.setCookie.length, 0);
  assert.equal(got.expiresAt, "2099-01-01T00:00:00.000Z");
});

test("gateCookieHeader sends the shop gate and rejects header injection", () => {
  assert.equal(gateCookieHeader("v2.1.logan.desk.abc"), "bf_shop_gate=v2.1.logan.desk.abc");
  assert.equal(gateCookieHeader(""), "");
  assert.equal(gateCookieHeader("bad\r\nX-Injected: 1"), "");
  assert.equal(gateCookieHeader("a; b=c"), "");
});

test("parseGateSetCookie reads bf_shop_gate Set-Cookie details", () => {
  const details = parseGateSetCookie(
    "bf_shop_gate=v2.99.logan.desk.mac; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=120",
  );
  assert.equal(details.name, "bf_shop_gate");
  assert.equal(details.value, "v2.99.logan.desk.mac");
  assert.equal(details.path, "/");
  assert.equal(details.httpOnly, true);
  assert.equal(details.secure, true);
  assert.equal(details.sameSite, "lax");
  const none = parseGateSetCookie(
    "bf_shop_gate=v2.99.logan.desk.mac; Path=/; HttpOnly; Secure; SameSite=None",
  );
  assert.equal(none.sameSite, "no_restriction");
  assert.equal(parseGateSetCookie("bf_shop_gate=v2.plain; Path=/").sameSite, "no_restriction");
  assert.equal(details.url, `${SHOP_BASE}/`);
  assert.ok(details.expirationDate > Math.floor(Date.now() / 1000));
  assert.equal(parseGateSetCookie("other=1; Path=/"), null);
});

test("requestFirefoxHandoff returns shop URL and rejects off-host urls", async () => {
  const good = await requestFirefoxHandoff("tok", async () => ({
    status: 200,
    async json() {
      return { url: `${SHOP_BASE}/api/widget/session/handoff/abc` };
    },
  }));
  assert.equal(good.url, `${SHOP_BASE}/api/widget/session/handoff/abc`);

  await assert.rejects(
    () =>
      requestFirefoxHandoff("tok", async () => ({
        status: 200,
        async json() {
          return { url: "https://evil.example/steal" };
        },
      })),
    (err) => err && err.code === "handoff_bad_url",
  );

  await assert.rejects(
    () =>
      requestFirefoxHandoff("tok", async () => ({
        status: 429,
        async json() {
          return { error: "rate_limited" };
        },
      })),
    (err) => err && err.code === "rate_limited",
  );
});

test("revokeWidgetSession retries until the shop ends the session, and leaves the file alone", async () => {
  const run = async (answers) => {
    const waits = [];
    let calls = 0;
    const revoked = await revokeWidgetSession(
      "tok",
      async (url, init) => {
        assert.equal(url, `${SHOP_BASE}/api/widget/logout`);
        assert.equal(init.headers.Authorization, "Bearer tok");
        const status = answers[Math.min(calls, answers.length - 1)];
        calls += 1;
        if (!status) throw new Error("offline");
        return { ok: status < 300, status };
      },
      { retryDelaysMs: [1, 2], sleep: async (ms) => waits.push(ms) },
    );
    return { revoked, calls, waits };
  };
  assert.deepEqual(await run([200]), { revoked: true, calls: 1, waits: [] });
  assert.deepEqual(await run([0, 503, 200]), { revoked: true, calls: 3, waits: [1, 2] });
  assert.deepEqual(await run([401]), { revoked: true, calls: 1, waits: [] });
  assert.deepEqual(await run([500]), { revoked: false, calls: 3, waits: [1, 2] });
});
