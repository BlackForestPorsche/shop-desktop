"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { pathToFileURL } = require("node:url");

const ROOT = path.join(__dirname, "..");
const SERVER = path.join(ROOT, "labels", "server.mjs");
const SHOP = "https://shop.blackforestautomotive.com";
const DESK = "chrome-extension://dghgdpkokecjeffbkghjahhhipdhlnkk";

function request(port, { method = "GET", path: reqPath = "/", headers = {}, body } = {}) {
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
    if (payload) req.end(payload);
    else req.end();
  });
}

const TEST_SECRET = "0123456789abcdef".repeat(4);

async function withLabels(run) {
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "bf-labels-auth-"));
  const toolsDir = fs.mkdtempSync(path.join(os.tmpdir(), "bf-labels-tools-"));
  const secretDir = path.join(toolsDir, "blackforest-tools");
  fs.mkdirSync(secretDir, { recursive: true });
  fs.writeFileSync(path.join(secretDir, "desk-bridge-secret"), `${TEST_SECRET}\n`);
  const child = spawn(process.execPath, [SERVER], {
    cwd: path.join(ROOT, "labels"),
    env: {
      ...process.env,
      PORT: "0",
      LABELS_HOST: "127.0.0.1",
      LABELS_DATA_DIR: dataDir,
      XDG_DATA_HOME: toolsDir,
      LOCALAPPDATA: toolsDir,
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let stdout = "";
  const port = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`Labels did not start: ${stdout}`)), 8000);
    child.stdout.on("data", (chunk) => {
      stdout += chunk.toString("utf8");
      const match = stdout.match(/Labels listening on 127\.0\.0\.1:(\d+)/);
      if (match) {
        clearTimeout(timer);
        resolve(Number(match[1]));
      }
    });
    child.on("error", (error) => {
      clearTimeout(timer);
      reject(error);
    });
    child.on("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`Labels exited ${code}: ${stdout}`));
    });
  });
  try {
    await run(port);
  } finally {
    child.kill("SIGTERM");
    fs.rmSync(dataDir, { recursive: true, force: true });
    fs.rmSync(toolsDir, { recursive: true, force: true });
  }
}

function secretHeaders(extra = {}) {
  return { "x-blackforest-bridge-secret": TEST_SECRET, ...extra };
}

test("Labels print and save refuse no Origin, and Create RO dry-run stays available to Desk", async () => {
  await withLabels(async (port) => {
    const missingPrint = await request(port, {
      method: "POST",
      path: "/api/print",
      headers: { "content-type": "image/png" },
      body: "not-a-label",
    });
    assert.equal(missingPrint.status, 403);
    assert.equal(missingPrint.body.error, "origin_not_allowed");

    const missingSave = await request(port, {
      method: "PUT",
      path: "/api/labels",
      body: { docs: [], activeId: "" },
    });
    assert.equal(missingSave.status, 403);

    const missingRo = await request(port, {
      method: "POST",
      path: "/api/print-ro?dryRun=1",
      body: { lastName: "Test", model: "911", dryRun: true },
    });
    assert.equal(missingRo.status, 403);

    const foreign = await request(port, {
      method: "POST",
      path: "/api/print-ro?dryRun=1",
      headers: { origin: "chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef" },
      body: { lastName: "Test", model: "911", dryRun: true },
    });
    assert.equal(foreign.status, 403);

    const shopNoSecret = await request(port, {
      method: "PUT",
      path: "/api/labels",
      headers: { origin: SHOP },
      body: { docs: [], activeId: "" },
    });
    assert.equal(shopNoSecret.status, 401);

    const shopSave = await request(port, {
      method: "PUT",
      path: "/api/labels",
      headers: secretHeaders({ origin: SHOP }),
      body: { docs: [], activeId: "" },
    });
    assert.equal(shopSave.status, 200);
    assert.equal(shopSave.body.ok, true);

    const deskNoSecret = await request(port, {
      method: "POST",
      path: "/api/print-ro?dryRun=1",
      headers: { origin: DESK },
      body: { lastName: "Test", model: "911" },
    });
    assert.equal(deskNoSecret.status, 401);

    const deskDry = await request(port, {
      method: "POST",
      path: "/api/print-ro?dryRun=1",
      headers: secretHeaders({ origin: DESK }),
      body: { lastName: "Test", model: "911" },
    });
    assert.equal(deskDry.status, 200);
    assert.equal(deskDry.body.ok, true);
    assert.equal(deskDry.body.dryRun, true);
    assert.equal(deskDry.body.printed, false);

    const editorSave = await request(port, {
      method: "PUT",
      path: "/api/labels",
      headers: secretHeaders({ origin: `http://127.0.0.1:${port}` }),
      body: { docs: [], activeId: "" },
    });
    assert.equal(editorSave.status, 200);
  });
});

test("a malformed request address gets a 400 and Labels keeps running", async () => {
  await withLabels(async (port) => {
    const bad = await request(port, { path: "//" });
    assert.equal(bad.status, 400);
    const page = await request(port, { path: "/" });
    assert.equal(page.status, 200);
  });
});

test("printer checks refuse other websites", async () => {
  await withLabels(async (port) => {
    const foreign = await request(port, { path: "/api/printer", headers: { origin: "https://evil.example" } });
    assert.equal(foreign.status, 403);
    const noCors = await request(port, { path: "/api/printer", headers: { "sec-fetch-site": "cross-site" } });
    assert.equal(noCors.status, 403);
  });
});

test("printer checks share one probe and reuse its answer briefly", async () => {
  const { sharedProbe } = await import(pathToFileURL(path.join(ROOT, "labels", "shared", "probe.mjs")).href);
  let runs = 0;
  let clock = 0;
  let release;
  const probe = sharedProbe(
    () => {
      runs += 1;
      return new Promise((resolve) => (release = () => resolve(runs)));
    },
    2_000,
    () => clock,
  );
  const waiting = [probe(), probe(), probe()];
  await Promise.resolve();
  release();
  assert.deepEqual(await Promise.all(waiting), [1, 1, 1]);
  clock = 1_999;
  assert.equal(await probe(), 1);
  clock = 2_000;
  const next = probe();
  await Promise.resolve();
  release();
  assert.equal(await next, 2);
});

test("Labels refuses requests addressed to another host name or port", async () => {
  await withLabels(async (port) => {
    for (const host of ["evil.example", `evil.example:${port}`, "127.0.0.1:1", `127.0.0.1.evil.example:${port}`]) {
      const res = await request(port, { path: "/api/labels", headers: { host } });
      assert.equal(res.status, 403, host);
      assert.equal(res.body.error, "host_not_allowed");
    }
    for (const host of [`127.0.0.1:${port}`, `localhost:${port}`, `[::1]:${port}`]) {
      assert.equal((await request(port, { path: "/api/labels", headers: secretHeaders({ host }) })).status, 200, host);
    }
  });
});

test("the Labels page cannot be framed", async () => {
  await withLabels(async (port) => {
    const page = await request(port, { path: "/" });
    assert.equal(page.status, 200);
    assert.equal(page.headers["x-frame-options"], "DENY");
    assert.equal(page.headers["content-security-policy"], "frame-ancestors 'none'");
  });
});

test("the Desk update route needs the local editor", async () => {
  await withLabels(async (port) => {
    const update = (headers) => request(port, { method: "POST", path: "/api/update-desk-extension", headers });
    assert.equal((await update({})).status, 403);
    assert.equal((await update({ origin: SHOP })).status, 403);
    assert.equal((await update({ origin: DESK })).status, 403);
    const local = await update(secretHeaders({ origin: `http://127.0.0.1:${port}` }));
    assert.notEqual(local.status, 401);
    assert.notEqual(local.status, 403);
  });
});

test("the bridge secret must match the file Tools wrote", async () => {
  const { hasBridgeSecret } = await import(
    pathToFileURL(path.join(ROOT, "labels", "shared", "bridge-secret.mjs")).href
  );
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "bf-labels-secret-"));
  try {
    const file = path.join(dir, "desk-bridge-secret");
    const made = "ab".repeat(32);
    const req = (value) => ({ headers: { "x-blackforest-bridge-secret": value } });
    assert.equal(hasBridgeSecret(req(""), file), false);
    fs.writeFileSync(file, `${made}\n`);
    assert.equal(hasBridgeSecret(req(made), file), true);
    assert.equal(hasBridgeSecret(req(`${made}0`), file), false);
    assert.equal(hasBridgeSecret({ headers: {} }, file), false);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("another program's page on this computer is refused", async () => {
  await withLabels(async (port) => {
    const read = (origin) => request(port, { path: "/api/labels", headers: { origin } });
    assert.equal((await read("http://localhost:1")).status, 403);
    assert.equal((await read("http://127.0.0.1")).status, 403);
    assert.equal((await read(`http://localhost:${port}`)).status, 401);
    assert.equal((await request(port, { path: "/api/labels", headers: secretHeaders({ origin: `http://localhost:${port}` }) })).status, 200);
  });
});

test("Labels proves itself to Desk and Tools, not to a website", async () => {
  const nonce = "ab".repeat(16);
  const { createHmac } = require("node:crypto");
  await withLabels(async (port) => {
    const ask = (headers) => request(port, { path: `/api/prove?nonce=${nonce}`, headers });
    const desk = await ask({ origin: DESK });
    const lines = ["bf-labels-1", "hello", `127.0.0.1:${port}`, nonce];
    const secret = TEST_SECRET;
    assert.equal(desk.body.proof, createHmac("sha256", secret).update(lines.join("\n")).digest("hex"));
    assert.equal(desk.headers["access-control-allow-origin"], DESK);
    assert.equal((await ask({})).status, 200);
    assert.equal((await ask({ origin: SHOP })).headers["access-control-allow-origin"], undefined);
    assert.equal((await request(port, { path: "/api/prove" })).status, 503);
  });
});
