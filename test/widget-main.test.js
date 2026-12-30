"use strict";

// Runs the real widget-main.js with stand-ins for Electron and the shop.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const Module = require("node:module");
const os = require("node:os");
const path = require("node:path");

const root = fs.mkdtempSync(path.join(os.tmpdir(), "bf-widget-main-"));
process.env.LOCALAPPDATA = root;
process.env.XDG_DATA_HOME = root;
test.after(() => fs.rmSync(root, { recursive: true, force: true }));

// The widget's own timers are not wanted here; the tests call what they need.
const timers = [];
const realSetInterval = global.setInterval;
const realSetTimeout = global.setTimeout;
global.setInterval = (fn) => {
  timers.push(fn);
  return { unref() {} };
};
global.setTimeout = (fn, ms) => (ms >= 1000 ? { unref() {} } : realSetTimeout(fn, ms));

const handlers = new Map();
let shown = null;
class FakeWindow {
  constructor() {
    this.webContents = { send: (_channel, state) => (shown = state) };
  }
  isDestroyed() {
    return false;
  }
  once() {}
  on() {}
  loadFile() {}
}
const electron = {
  app: {
    setName() {},
    setAppUserModelId() {},
    setPath() {},
    getPath: () => root,
    getVersion: () => "0.0.0",
    commandLine: { appendSwitch() {} },
    whenReady: () => Promise.resolve(),
    on() {},
  },
  BrowserWindow: FakeWindow,
  Menu: { buildFromTemplate: () => ({}), setApplicationMenu() {} },
  Tray: class {},
  dialog: {},
  shell: {},
  ipcMain: { handle: (name, fn) => handlers.set(name, (arg) => fn(null, arg)) },
  nativeImage: { createFromPath: () => ({ isEmpty: () => true }) },
};
const realLoad = Module._load;
Module._load = function (request, ...rest) {
  return request === "electron" ? electron : realLoad.call(this, request, ...rest);
};

const Api = require("../src/widget-api");
const { readSession, writeSession, clearSession } = require("../src/widget-session");
const { readLatch, clearLatch, sessionId } = require("../src/lock-latch");

const HOUR = 3_600_000;
const makeSession = (person, over = {}) => ({
  token: `tok-${person}`,
  expiresAt: new Date(Date.now() + 5 * HOUR).toISOString(),
  person,
  role: "desk",
  loginAt: new Date().toISOString(),
  ...over,
});
const view = (title) => ({ status: 200, body: { title, items: [] } });
/** An answer the test gives when it wants to. */
function held() {
  let give;
  const answer = new Promise((resolve) => (give = resolve));
  return { answer, give };
}
const settle = () => new Promise((resolve) => setImmediate(() => setImmediate(resolve)));

let follow = null;
test.before(async () => {
  Api.listPeople = async () => ({ status: 404 });
  Api.fetchView = async () => view("nothing yet");
  // No test may reach the real shop.
  Api.refresh = async () => ({ status: 503 });
  Api.logout = async () => ({ status: 200 });
  Api.login = async () => ({ status: 503 });
  Api.createNote = async () => ({ status: 503 });
  require("node:https").request = () => {
    throw new Error("a widget test tried to use the network");
  };
  require("../src/widget-main");
  await settle();
  // createWindow, then two timers: the view poll and the shared file follower.
  follow = timers[1];
  global.setInterval = realSetInterval;
});

/** Start each test signed in as Logan with his view on screen. */
async function signedInAsLogan(over) {
  clearLatch();
  Api.fetchView = async () => view("Logan's view");
  writeSession(makeSession("logan", over));
  follow();
  await settle();
  assert.equal(shown.session.person, "logan");
  assert.equal(shown.viewPayload.title, "Logan's view");
}

test("another person never sees the last person's view", async () => {
  await signedInAsLogan();
  const next = held();
  Api.fetchView = () => next.answer;
  writeSession(makeSession("stephen"));
  follow();
  await settle();
  assert.equal(shown.session.person, "stephen");
  assert.equal(shown.viewPayload, null, "hidden before the new view is there");
  next.give({ status: 403, body: null });
  await settle();
  assert.equal(shown.viewPayload, null);
});

test("a late view for the last person is thrown away", async () => {
  await signedInAsLogan();
  const late = held();
  Api.fetchView = () => late.answer;
  const refresh = handlers.get("widget:refresh")();
  await settle();
  await handlers.get("widget:logout")();
  late.give(view("Logan's view"));
  await refresh;
  assert.equal(shown.session, null);
  assert.equal(shown.viewPayload, null);
});

/** Logan's session is about to run out, so the next refresh renews it first. */
async function renewingAsLogan() {
  const answer = held();
  const loggedOut = [];
  Api.refresh = () => answer.answer;
  Api.logout = async (token) => loggedOut.push(token);
  clearLatch();
  Api.fetchView = async () => view("Logan's view");
  writeSession(makeSession("logan", { expiresAt: new Date(Date.now() + HOUR / 6).toISOString() }));
  follow();
  await settle();
  const renewed = {
    status: 200,
    body: { token: "tok-renewed", expiresAt: makeSession("logan").expiresAt, person: "logan", role: "desk" },
  };
  return { give: () => answer.give(renewed), loggedOut };
}

test("a renewal that nothing interrupts is saved", async () => {
  const { give, loggedOut } = await renewingAsLogan();
  give();
  await settle();
  assert.equal(readSession().token, "tok-renewed");
  assert.equal(shown.viewPayload.title, "Logan's view");
  assert.deepEqual(loggedOut, []);
});

test("a lock during a renewal wins, and the new token is ended", async () => {
  const { give, loggedOut } = await renewingAsLogan();
  // Tools or another widget locked: only the shared file says so.
  clearSession();
  give();
  await settle();
  assert.equal(readSession(), null);
  assert.equal(shown.session, null);
  assert.equal(shown.viewPayload, null);
  assert.deepEqual(loggedOut, ["tok-renewed"]);
});

test("an unlock by somebody else during a renewal is kept", async () => {
  const { give, loggedOut } = await renewingAsLogan();
  writeSession(makeSession("stephen"));
  give();
  await settle();
  assert.equal(readSession().person, "stephen");
  assert.equal(shown.session.person, "stephen");
  assert.deepEqual(loggedOut, ["tok-renewed"]);
});

test("Lock works at once, before the shop answers", async () => {
  await signedInAsLogan();
  const slow = held();
  const asked = [];
  Api.logout = (token) => {
    asked.push(token);
    return slow.answer;
  };
  const lock = handlers.get("widget:logout")();
  assert.equal(shown.session, null);
  assert.equal(shown.viewPayload, null);
  assert.equal(shown.busy, false);
  assert.equal(readSession(), null);
  assert.deepEqual(readLatch().revoked, [sessionId(makeSession("logan"))]);
  assert.deepEqual(asked, ["tok-logan"]);
  slow.give({ status: 200 });
  await lock;
});

test("a locked session whose file could not be deleted does not sign the widget in again", async () => {
  await signedInAsLogan();
  Api.logout = async () => ({ status: 200 });
  await handlers.get("widget:logout")();
  writeSession(makeSession("logan"));
  follow();
  await settle();
  assert.equal(shown.session, null);
  assert.equal(readSession(), null, "deleted on the next look");

  writeSession(makeSession("stephen"));
  follow();
  await settle();
  assert.equal(shown.session.person, "stephen");
});
