"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const {
  startDeskSessionBridge,
  PATH_SESSION,
  PATH_LOCK,
  PATH_FOLLOW,
} = require("../src/desk-session-bridge");
const {
  allowedCorsOrigin,
  bridgeCallerAuthorized,
  bridgeSecretPath,
  deskExtensionOrigins,
  createDeskOriginCache,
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

function request(port, { method = "GET", path: reqPath = PATH_SESSION, headers = {}, body } = {}) {
  return new Promise((resolve, reject) => {
    const payload = body == null ? null : Buffer.from(typeof body === "string" ? body : JSON.stringify(body));
    const req = http.request(
      {
        hostname: "127.0.0.1",
        port,
        path: reqPath,
        method,
        headers: payload
          ? { "content-type": "application/json", "content-length": payload.length, ...headers }
          : headers,
      },
      (res) => {
        const chunks = [];
        res.on("data", (chunk) => chunks.push(chunk));
        res.on("end", () => {
          const text = Buffer.concat(chunks).toString("utf8");
          let parsed = null;
          try {
            parsed = text ? JSON.parse(text) : null;
          } catch {
            parsed = text;
          }
          resolve({ status: res.statusCode, headers: res.headers, body: parsed, text });
        });
      },
    );
    req.on("error", reject);
    if (payload) {
      req.end(payload);
    } else {
      req.end();
    }
  });
}

async function withBridge(run, opts = {}) {
  const bridge = startDeskSessionBridge({
    port: 0,
    bridgeSecret: TEST_BRIDGE_SECRET,
    readSession: () => SESSION,
    peekSession: () => SESSION,
    requireProof: false,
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

test("Desk extension origin cannot import the session without the local secret", async () => {
  await withBridge(async (port) => {
    const res = await request(port, {
      headers: { origin: DESK_ORIGIN },
    });
    assert.equal(res.status, 401);
    assert.equal(res.body.error, "unauthorized");
    assert.equal(res.body.token, undefined);
    assert.equal(res.headers["access-control-allow-origin"], DESK_ORIGIN);
    assert.notEqual(res.headers["access-control-allow-origin"], "*");
  });
});

test("this profile's Firefox Desk origin cannot import the session without the local secret", async () => {
  const firefoxOrigin = `moz-extension://${DESK_FIREFOX_UUID}`;
  await withBridge(
    async (port) => {
      const res = await request(port, { headers: { origin: firefoxOrigin } });
      assert.equal(res.status, 401);
      assert.equal(res.body.token, undefined);
      assert.equal(res.headers["access-control-allow-origin"], firefoxOrigin);
    },
    { deskExtensionOrigins: [firefoxOrigin] },
  );
});

test("Desk extension origin can import the session when it sends the local secret", async () => {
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
    assert.equal(res.headers["access-control-allow-origin"], DESK_ORIGIN);
  });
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

test("lock, follow, publish, and delete refuse a caller with no secret and no Desk origin", async () => {
  let written = { ...SESSION };
  let lockCalls = 0;
  let followCalls = 0;
  await withBridge(
    async (port) => {
      const publish = await request(port, {
        method: "POST",
        body: { token: "stolen", expiresAt: "2099-01-01T00:00:00.000Z", person: "logan" },
      });
      assert.equal(publish.status, 401);
      assert.equal(publish.body.error, "unauthorized");
      assert.equal(written.token, SESSION.token);

      const lock = await request(port, { method: "POST", path: PATH_LOCK });
      assert.equal(lock.status, 401);
      assert.equal(lockCalls, 0);

      const del = await request(port, { method: "DELETE" });
      assert.equal(del.status, 401);
      assert.equal(written.token, SESSION.token);

      const follow = await request(port, {
        method: "POST",
        path: PATH_FOLLOW,
        body: { ro: "1042", event: "open" },
      });
      assert.equal(follow.status, 401);
      assert.equal(followCalls, 0);

      const shop = await request(port, {
        method: "POST",
        path: PATH_LOCK,
        headers: { origin: "https://shop.blackforestautomotive.com" },
      });
      assert.equal(shop.status, 401);
      assert.equal(lockCalls, 0);

      const foreignExt = await request(port, {
        method: "POST",
        path: PATH_FOLLOW,
        headers: { origin: "chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef" },
        body: { ro: "1042", event: "open" },
      });
      assert.equal(foreignExt.status, 401);
      assert.equal(followCalls, 0);
    },
    {
      readSession: () => written,
      writeSession: (next) => {
        written = next;
      },
      onLock: async () => {
        lockCalls += 1;
        written = null;
      },
      onFollow: () => {
        followCalls += 1;
        return { ok: true, followed: true, reason: "open_job" };
      },
    },
  );
});

test("the local secret still allows lock, follow, publish, and delete", async () => {
  let written = null;
  let lockCalls = 0;
  let followCalls = 0;
  await withBridge(
    async (port) => {
      const publish = await request(port, {
        method: "POST",
        headers: { "x-blackforest-bridge-secret": TEST_BRIDGE_SECRET },
        body: { token: "from-dashboard", expiresAt: "2099-01-01T00:00:00.000Z", person: "logan" },
      });
      assert.equal(publish.status, 200);
      assert.equal(written.token, "from-dashboard");

      const follow = await request(port, {
        method: "POST",
        path: PATH_FOLLOW,
        headers: { "x-blackforest-bridge-secret": TEST_BRIDGE_SECRET },
        body: { ro: "1042", event: "open" },
      });
      assert.equal(follow.status, 200);
      assert.equal(followCalls, 1);

      const lock = await request(port, {
        method: "POST",
        path: PATH_LOCK,
        headers: { "x-blackforest-bridge-secret": TEST_BRIDGE_SECRET },
      });
      assert.equal(lock.status, 200);
      assert.equal(lockCalls, 1);
    },
    {
      readSession: () => written,
      writeSession: (next) => {
        written = next;
      },
      onLock: async () => {
        lockCalls += 1;
        written = null;
      },
      onFollow: () => {
        followCalls += 1;
        return { ok: true, followed: true, reason: "open_job" };
      },
    },
  );
});

test("the installed Desk origin cannot lock, follow, publish, or delete without the secret", async () => {
  let written = { ...SESSION };
  let lockCalls = 0;
  let followCalls = 0;
  await withBridge(
    async (port) => {
      const publish = await request(port, {
        method: "POST",
        headers: { origin: DESK_ORIGIN },
        body: { token: "from-desk", expiresAt: "2099-01-01T00:00:00.000Z", person: "logan" },
      });
      assert.equal(publish.status, 401);
      assert.equal(written.token, SESSION.token);

      const follow = await request(port, {
        method: "POST",
        path: PATH_FOLLOW,
        headers: { origin: DESK_ORIGIN },
        body: { ro: "1042", event: "open" },
      });
      assert.equal(follow.status, 401);
      assert.equal(followCalls, 0);

      const del = await request(port, {
        method: "DELETE",
        headers: { origin: DESK_ORIGIN },
      });
      assert.equal(del.status, 401);
      assert.equal(lockCalls, 0);
    },
    {
      deskExtensionOrigins: [DESK_ORIGIN],
      readSession: () => written,
      writeSession: (next) => {
        written = next;
      },
      onLock: async () => {
        lockCalls += 1;
        written = null;
      },
      onFollow: () => {
        followCalls += 1;
        return { ok: true, followed: true, reason: "open_job" };
      },
    },
  );
});

test("bridgeCallerAuthorized requires the secret even for the Desk origin", () => {
  const deskOrigins = new Set([DESK_ORIGIN]);
  assert.equal(
    bridgeCallerAuthorized({ headers: { origin: DESK_ORIGIN } }, TEST_BRIDGE_SECRET, deskOrigins).ok,
    false,
  );
  assert.equal(
    bridgeCallerAuthorized(
      { headers: { origin: DESK_ORIGIN, "x-blackforest-bridge-secret": TEST_BRIDGE_SECRET } },
      TEST_BRIDGE_SECRET,
      deskOrigins,
    ).ok,
    true,
  );
  assert.equal(
    bridgeCallerAuthorized(
      { headers: { "x-blackforest-bridge-secret": TEST_BRIDGE_SECRET } },
      TEST_BRIDGE_SECRET,
      deskOrigins,
    ).ok,
    true,
  );
  assert.equal(bridgeCallerAuthorized({ headers: {} }, TEST_BRIDGE_SECRET, deskOrigins).status, 401);
  assert.equal(
    bridgeCallerAuthorized(
      { headers: { origin: "https://evil.example" } },
      TEST_BRIDGE_SECRET,
      deskOrigins,
    ).status,
    401,
  );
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

test("the installed Desk list is cached, with an early re-read for an unknown extension", () => {
  let reads = 0;
  let clock = 0;
  let installed = new Set(["chrome-extension://one"]);
  const origins = createDeskOriginCache({
    read: () => {
      reads += 1;
      return installed;
    },
    now: () => clock,
  });
  assert.equal(origins("").size, 0);
  assert.equal(origins("https://evil.example").size, 0);
  assert.equal(reads, 0, "only extension origins read the profiles");
  for (let i = 0; i < 50; i += 1) {
    assert.equal(origins("chrome-extension://one").has("chrome-extension://one"), true);
    origins("chrome-extension://unknown");
  }
  assert.equal(reads, 1);
  installed = new Set(["moz-extension://two"]);
  clock = 2_000;
  assert.equal(origins("moz-extension://two").has("moz-extension://two"), true);
  assert.equal(reads, 2);
  clock = 32_000;
  origins("moz-extension://two");
  assert.equal(reads, 3);
});

test("Desk is known by its folder or a listed id, not by the extension name", async () => {
  const { pathToFileURL } = require("node:url");
  const { deskExtensionOrigins } = require("../src/desk-bridge-auth");
  const labels = await import(
    pathToFileURL(path.join(__dirname, "..", "labels", "shared", "desk-origins.mjs")).href
  );
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bf-desk-id-"));
  const env = { LOCALAPPDATA: home, APPDATA: home, XDG_CONFIG_HOME: home, XDG_DATA_HOME: home };
  const win = process.platform === "win32";
  const profile = path.join(home, ...(win ? ["Google", "Chrome", "User Data"] : ["google-chrome"]), "Default");
  const id = "abcdefghijklmnopabcdefghijklmnop";
  const known = (folder) => {
    fs.mkdirSync(profile, { recursive: true });
    fs.writeFileSync(
      path.join(profile, "Preferences"),
      JSON.stringify({
        extensions: { settings: { [id]: { path: folder, manifest: { name: "Black Forest Desk" } } } },
      }),
    );
    return [deskExtensionOrigins, labels.deskExtensionOrigins].map((read) =>
      read(env, process.platform, home).has(`chrome-extension://${id}`),
    );
  };
  try {
    assert.deepEqual(known(path.join(home, "Downloads", "Desk")), [false, false]);
    assert.deepEqual(known(path.join(home, "label-connect", "extension", "chromium")), [true, true]);
    fs.mkdirSync(path.join(home, "blackforest-tools"), { recursive: true });
    fs.writeFileSync(path.join(home, "blackforest-tools", "desk-extension-ids.txt"), `# Front desk\r\n${id}\r\n`);
    assert.deepEqual(known(path.join(home, "Downloads", "Desk")), [true, true]);
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
});
