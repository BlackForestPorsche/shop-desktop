"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const { AUTH_HEADER, PROOF_HEADER, createBridgeProof, proofRequired } = require("../src/bridge-proof");
const { startDeskSessionBridge } = require("../src/desk-session-bridge");

const SECRET = "0123456789abcdef".repeat(4);
const NONCE = "ab".repeat(16);
const SESSION = { token: "desk-tok", expiresAt: "2099-01-01T00:00:00.000Z", person: "logan", role: "desk" };
const hmac = (...lines) => crypto.createHmac("sha256", SECRET).update(lines.join("\n")).digest("hex");
const hash = (text) => crypto.createHash("sha256").update(text).digest("hex");

/** The same values are checked in bridge_proof.rs and in label-connect's tools-proof test. */
const SHARED = {
  hello: "4e739604516e6815f6eff00d9e9db11c5ac17cfdc509a0699ad876f09655d88e",
  request: "3438b86dfcda5ed3a023c722d1a0e9ac6592fe27c22b73aedaa56888d12f9b09",
  reply: "652086af1ddfaa0e1f1b9df04d36481fb2155c2285871d2998424bfb3a0bf2e3",
};

test("Tools and Desk compute the same proofs", () => {
  const instance = "cd".repeat(16);
  const address = "127.0.0.1:8788";
  let clock = 1_700_000_000_000;
  const proof = createBridgeProof(SECRET, { instance, now: () => clock });
  assert.equal(proof.hello(address, NONCE).proof, SHARED.hello);
  assert.equal(proof.reply({ address, nonce: NONCE, status: 200, body: '{"ok":true}' }), SHARED.reply);
  const request = {
    header: `v1 ${instance} 1700000000000 ${NONCE} ${SHARED.request}`,
    address,
    method: "POST",
    target: "/v1/widget-session?x=1",
    body: '{"a":"\u00e9"}',
  };
  for (const change of [
    { body: "{}" },
    { method: "DELETE" },
    { target: "/v1/lock" },
    { address: "127.0.0.1:8789" },
    { header: request.header.replace("v1 cd", "v1 ce") },
    { header: `${request.header} x` },
    { header: "" },
  ]) {
    assert.equal(proof.accept({ ...request, ...change }), "", JSON.stringify(change));
  }
  clock += 60_001;
  assert.equal(proof.accept(request), "", "too old");
  clock -= 60_001;
  assert.equal(proof.accept(request), NONCE);
  assert.equal(proof.accept(request), "", "each request counts once");
  assert.equal(createBridgeProof(SECRET).hello(address, "hello\nx"), null);
  assert.equal(createBridgeProof("").hello(address, NONCE), null);
});

async function withBridge(opts, run) {
  const bridge = startDeskSessionBridge({
    port: 0,
    ipv6: false,
    bridgeSecret: SECRET,
    readSession: () => SESSION,
    writeSession: () => {},
    deskExtensionOrigins: [],
    ...opts,
  });
  await bridge.ready;
  const address = `127.0.0.1:${bridge.server.address().port}`;
  try {
    await run(address);
  } finally {
    await bridge.close();
  }
}

async function hello(address) {
  const response = await fetch(`http://${address}/v1/hello?nonce=${NONCE}`);
  const body = await response.json();
  assert.equal(body.proof, hmac("bf-bridge-1", "hello", address, NONCE, body.instance));
  return body.instance;
}

function signed(address, instance, { method = "GET", target, body = "" }) {
  const nonce = crypto.randomBytes(16).toString("hex");
  const time = String(Date.now());
  const mac = hmac("bf-bridge-1", "request", address, instance, time, nonce, method, target, hash(body));
  return {
    nonce,
    send: () =>
      fetch(`http://${address}${target}`, {
        method,
        headers: { [AUTH_HEADER]: `v1 ${instance} ${time} ${nonce} ${mac}` },
        ...(body ? { body } : {}),
      }),
  };
}

test("Desk gets the session with a signed request, and the reply is signed too", async () => {
  const published = [];
  await withBridge({ requireProof: true, onPublished: (session) => published.push(session) }, async (address) => {
    const instance = await hello(address);
    const call = signed(address, instance, { target: "/v1/widget-session" });
    const response = await call.send();
    const text = await response.text();
    assert.equal(JSON.parse(text).token, "desk-tok");
    assert.equal(
      response.headers.get(PROOF_HEADER),
      hmac("bf-bridge-1", "reply", address, instance, call.nonce, "200", hash(text)),
    );
    assert.equal((await call.send()).status, 401, "the same request again");

    const body = JSON.stringify({ token: "site", expiresAt: "2099-01-01T00:00:00.000Z", person: "ren\u00e9e" });
    assert.equal((await signed(address, instance, { method: "POST", target: "/v1/widget-session", body }).send()).status, 200);
    assert.equal(published[0].person, "ren\u00e9e");
    assert.equal((await signed(address, "00".repeat(16), { target: "/v1/widget-session" }).send()).status, 401);
  });
});

test("the secret itself works until the last step turns it off", async () => {
  const send = (address) =>
    fetch(`http://${address}/v1/widget-session`, { headers: { "x-blackforest-bridge-secret": SECRET } });
  await withBridge({ requireProof: false }, async (address) => assert.equal((await send(address)).status, 200));
  await withBridge({ requireProof: true }, async (address) => {
    assert.equal((await send(address)).status, 401);
    const bearer = await fetch(`http://${address}/v1/widget-session`, { headers: { authorization: `Bearer ${SECRET}` } });
    assert.equal(bearer.status, 401);
  });
  assert.equal(proofRequired({}), true);
  assert.equal(proofRequired({ BF_BRIDGE_STRICT: "1" }), true);
  assert.equal(proofRequired({ BF_BRIDGE_STRICT: "0" }), false);
});

test("a website may send the signature header and read the proof", async () => {
  await withBridge({}, async (address) => {
    const response = await fetch(`http://${address}/v1/widget-session`, { method: "OPTIONS" });
    assert.match(response.headers.get("access-control-allow-headers"), /X-Blackforest-Bridge-Auth/);
    assert.equal(response.headers.get("access-control-expose-headers"), PROOF_HEADER);
  });
});

test("after the last step /health tells only Desk who is signed in", async () => {
  let misses = 0;
  const expired = { ...SESSION, expiresAt: "2020-01-01T00:00:00.000Z" };
  const opts = {
    readSession: () => null,
    peekSession: () => expired,
    onSessionMiss: () => {
      misses += 1;
    },
    lockInfo: () => ({ locked: false, lockedAt: 5 }),
  };
  const read = async (address) => (await fetch(`http://${address}/health`)).json();
  await withBridge({ ...opts, requireProof: false }, async (address) => {
    assert.equal((await read(address)).person, "logan");
    assert.equal(misses, 1);
  });
  await withBridge({ ...opts, requireProof: true }, async (address) => {
    assert.deepEqual(await read(address), {
      ok: true,
      service: "blackforest-tools-desk-bridge",
      hasSession: false,
    });
    assert.equal(misses, 1, "a stranger does not make Tools ask the shop");
    const desk = await (await signed(address, await hello(address), { target: "/health" }).send()).json();
    assert.equal(desk.person, "logan");
    assert.equal(desk.lockedAt, 5);
    assert.equal(misses, 2);
  });
});

test("a clock set back does not leave the bridge refusing every request", () => {
  let clock = Date.UTC(2026, 0, 2);
  const instance = "a".repeat(32);
  const proof = createBridgeProof(SECRET, { instance, now: () => clock });
  const send = (i) => {
    const nonce = i.toString(16).padStart(32, "0");
    const lines = ["bf-bridge-1", "request", "addr", instance, String(clock), nonce, "GET", "/health",
      crypto.createHash("sha256").update("").digest("hex")];
    const sig = crypto.createHmac("sha256", SECRET).update(lines.join("\n")).digest("hex");
    return proof.accept({ header: `v1 ${instance} ${clock} ${nonce} ${sig}`, address: "addr", method: "GET", target: "/health", body: "" });
  };
  assert.ok(send(0));
  clock -= 60 * 60 * 1000;
  for (let i = 1; i <= 6000; i += 1) {
    assert.ok(send(i), `request ${i}`);
    clock += 400;
  }
});
