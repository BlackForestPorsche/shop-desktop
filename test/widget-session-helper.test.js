"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { readLatch, sessionId, acceptsPublish } = require("../src/lock-latch");

const HELPER = path.join(__dirname, "..", "scripts", "blackforest-widget-session");

test(
  "a Plasma lock leaves the latch Tools reads, an expiry does not, a PIN ends it",
  { skip: process.platform === "win32" ? "the Plasma helper is Linux only" : false },
  () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "bf-widget-helper-"));
    const env = { ...process.env, XDG_DATA_HOME: root };
    const run = (args, input) => {
      const done = spawnSync("bash", [HELPER, ...args], { env, input, encoding: "utf8" });
      assert.equal(done.status, 0, done.stderr);
    };
    const session = (token) => ({ token, expiresAt: "2099-01-01T00:00:00.000Z", person: "logan" });
    const file = path.join(root, "blackforest-tools", "widget-session.json");
    try {
      run(["write"], JSON.stringify(session("first")));
      run(["clear"]);
      assert.equal(readLatch(env), null);

      run(["write"], JSON.stringify(session("first")));
      run(["lock"]);
      assert.equal(fs.existsSync(file), false);
      const latch = readLatch(env);
      assert.deepEqual(latch.revoked, [sessionId(session("first"))]);
      assert.ok(Math.abs(Date.now() - latch.at) < 60_000);
      assert.equal(acceptsPublish(latch, session("first")), false);

      run(["write"], JSON.stringify(session("second")));
      assert.ok(readLatch(env), "a renewal is not an unlock");
      run(["lock"]);
      assert.deepEqual(readLatch(env).revoked, ["first", "second"].map((t) => sessionId(session(t))));
      assert.equal(readLatch(env).at, latch.at);

      run(["write", "unlock"], JSON.stringify(session("third")));
      assert.equal(readLatch(env), null);
      assert.equal(fs.existsSync(file), true);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  },
);

/** Start the helper the way the Plasma widget does and post to the address it prints. */
async function receive(env, payload) {
  const done = spawnSync("bash", [HELPER, "receive"], { env, encoding: "utf8", timeout: 10_000 });
  assert.equal(done.status, 0, done.stderr);
  const address = done.stdout.trim();
  assert.match(address, /^127\.0\.0\.1:\d+\/[0-9a-f]{48}$/);
  const post = (url, body) => fetch(url, { method: "POST", body: JSON.stringify(body) });
  const wrong = await post(`http://${address.split("/")[0]}/guess`, payload);
  assert.equal(wrong.status, 404);
  return (await post(`http://${address}`, payload)).status;
}

test(
  "the Plasma widget hands over a session without a command line",
  { skip: process.platform === "win32" ? "the Plasma helper is Linux only" : false },
  async () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "bf-widget-helper-"));
    const env = { ...process.env, XDG_DATA_HOME: root };
    const file = path.join(root, "blackforest-tools", "widget-session.json");
    const session = (token) => ({ token, expiresAt: "2099-01-01T00:00:00.000Z", person: "logan" });
    try {
      assert.equal(await receive(env, { unlock: true, session: session("first") }), 200);
      assert.deepEqual(JSON.parse(fs.readFileSync(file, "utf8")), session("first"));
      assert.equal(fs.statSync(file).mode & 0o777, 0o600);
      assert.equal(await receive(env, { unlock: true, session: { token: "x" } }), 400);
      assert.equal(JSON.parse(fs.readFileSync(file, "utf8")).token, "first");

      spawnSync("bash", [HELPER, "lock"], { env });
      assert.ok(readLatch(env));
      const renewal = { replaces: "first", session: session("renewed") };
      assert.equal(await receive(env, renewal), 409, "a lock during a renewal wins");
      assert.equal(fs.existsSync(file), false);
      assert.equal(await receive(env, { unlock: true, session: session("second") }), 200);
      assert.equal(readLatch(env), null);
      assert.equal(await receive(env, renewal), 409, "so does another sign-in");
      assert.equal(await receive(env, { ...renewal, replaces: "second" }), 200);
      assert.equal(JSON.parse(fs.readFileSync(file, "utf8")).token, "renewed");
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  },
);
