"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");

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
  fs.writeFileSync(path.join(toolsDir, "desk-bridge-secret"), `${TEST_SECRET}\n`);
  const child = spawn(process.execPath, [SERVER], {
    cwd: path.join(ROOT, "labels"),
    env: {
      ...process.env,
      PORT: "0",
      LABELS_HOST: "127.0.0.1",
      LABELS_DATA_DIR: dataDir,
      BF_TOOLS_SESSION_DIR: toolsDir,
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
