"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");
const {
  labelsPort,
  labelsUrl,
  labelsRootFromAppRoot,
  labelsServerEntry,
  startLabelsServer,
  stopLabelsServer,
  ensureLabelsDeps,
  readOwnerRecord,
  writeOwnerRecord,
  findOwnedLabels,
  isLabelsServerCommand,
} = require("../src/labels-server");

function tmpOwnerFile() {
  const fs = require("node:fs");
  const os = require("node:os");
  return path.join(fs.mkdtempSync(path.join(os.tmpdir(), "bft-labels-owner-")), "labels-server.json");
}

test("isLabelsServerCommand matches Tools and legacy label-connect", () => {
  assert.equal(isLabelsServerCommand("/home/logan/shop-desktop/labels/server.mjs"), true);
  assert.equal(isLabelsServerCommand("node /home/logan/label-connect/server.mjs"), true);
  assert.equal(isLabelsServerCommand("C:\\Users\\logan\\shop-desktop\\labels\\server.mjs"), true);
  assert.equal(isLabelsServerCommand("node /usr/bin/something-else.js"), false);
});

test("Windows process list finds Electron-as-Node Labels, not only node.exe", () => {
  const { parseProcessList, WINDOWS_LIST_LABELS_PROCESSES_SCRIPT, findLabelsLikeProcess } = require("../src/labels-server");
  assert.match(WINDOWS_LIST_LABELS_PROCESSES_SCRIPT, /labels\[\\\\\/\]\+server/);
  assert.match(WINDOWS_LIST_LABELS_PROCESSES_SCRIPT, /label-connect/);
  assert.doesNotMatch(WINDOWS_LIST_LABELS_PROCESSES_SCRIPT, /Name='node\.exe'/);

  const rows = parseProcessList(
    [
      '4120 "C:\\Users\\desk\\shop-desktop\\node_modules\\electron\\dist\\electron.exe" C:\\Users\\desk\\shop-desktop\\labels\\server.mjs',
      "88 C:\\Program Files\\nodejs\\node.exe C:\\Users\\desk\\label-connect\\server.mjs",
    ].join("\n"),
  );
  assert.equal(rows[0].pid, 4120);
  assert.match(rows[0].commandLine, /electron\.exe/i);
  assert.equal(rows[1].pid, 88);

  return findLabelsLikeProcess({
    listProcessesFn: async () => rows,
    excludePid: -1,
  }).then((found) => {
    assert.equal(found.pid, 4120);
    assert.equal(found.foreign, true);
  });
});

test("labelsPort defaults to 8080 and honors LABELS_PORT", () => {
  assert.equal(labelsPort({}), 8080);
  assert.equal(labelsPort({ LABELS_PORT: "8099" }), 8099);
  assert.equal(labelsPort({ BF_LABELS_PORT: "8100" }), 8100);
  assert.equal(labelsPort({ LABELS_PORT: "nope" }), 8080);
});

test("labelsUrl and vendored paths resolve under app root", () => {
  assert.equal(labelsUrl(8080), "http://127.0.0.1:8080/");
  const root = "/tmp/shop-desktop-fake";
  assert.equal(labelsRootFromAppRoot(root), path.join(root, "labels"));
  assert.equal(
    labelsServerEntry(path.join(root, "labels")),
    path.join(root, "labels", "server.mjs"),
  );
});

test("startLabelsServer adopts an already-healthy Labels endpoint", async () => {
  const handle = await startLabelsServer({
    appRoot: "/tmp/unused",
    ownerFile: tmpOwnerFile(),
    probeFn: async () => true,
    identifyFn: async () => true,
    corsProbeFn: async () => true,
    spawnFn: () => {
      throw new Error("should not spawn when adopted");
    },
  });
  assert.equal(handle.ok, true);
  assert.equal(handle.adopted, true);
  assert.equal(handle.owned, false);
  assert.equal(handle.child, null);
  assert.equal(handle.ours, null);
  assert.match(handle.reason, /adopted/i);
});

test("startLabelsServer reports missing vendor tree", async () => {
  const handle = await startLabelsServer({
    appRoot: path.join(__dirname, "no-such-app-root"),
    probeFn: async () => false,
    ensureDepsFn: () => ({ ok: true }),
  });
  assert.equal(handle.ok, false);
  assert.match(handle.reason, /missing/i);
});

test("startLabelsServer spawns vendored server when probe is cold then hot", async () => {
  const appRoot = path.join(__dirname, "..");
  let spawned = null;
  let probes = 0;
  const ownerFile = tmpOwnerFile();
  const handle = await startLabelsServer({
    appRoot,
    ownerFile,
    version: "1.5.34",
    identifyFn: async () => true,
    probeFn: async () => {
      probes += 1;
      return false;
    },
    waitFn: async () => true,
    ensureDepsFn: () => ({ ok: true, installed: false }),
    spawnFn: (bin, args, opts) => {
      spawned = { bin, args, opts };
      return {
        pid: 4242,
        unref() {},
        on() {},
        kill() {},
      };
    },
  });
  assert.equal(handle.ok, true);
  assert.equal(handle.owned, true);
  assert.equal(handle.adopted, false);
  assert.ok(spawned);
  assert.ok(String(spawned.args[0]).endsWith(`${path.sep}server.mjs`));
  assert.equal(spawned.opts.cwd, path.join(appRoot, "labels"));
  assert.equal(spawned.opts.env.PORT, "8080");
  assert.equal(spawned.opts.detached, true);
  assert.ok(probes >= 1);
  const record = readOwnerRecord(ownerFile);
  assert.equal(record.pid, 4242);
  assert.equal(record.port, 8080);
  assert.equal(record.version, "1.5.34");
  assert.ok(record.entry.endsWith(`${path.sep}server.mjs`));
});

test("a Labels server an earlier Tools started is recognized by its command line", async () => {
  const file = tmpOwnerFile();
  const entry = path.join("/home/desk/shop-desktop", "labels", "server.mjs");
  writeOwnerRecord({ pid: 5151, port: 8080, entry, version: "1.5.33" }, file);

  const ours = await findOwnedLabels({
    port: 8080,
    file,
    commandLineFn: async (pid) => (pid === 5151 ? `/usr/bin/node ${entry}` : ""),
  });
  assert.equal(ours.pid, 5151);
  assert.equal(ours.version, "1.5.33");

  // The same process id, reused by something else after a reboot, is not ours.
  const reused = await findOwnedLabels({
    port: 8080,
    file,
    commandLineFn: async () => "/usr/bin/firefox --new-tab",
  });
  assert.equal(reused, null);

  // The process is gone.
  assert.equal(await findOwnedLabels({ port: 8080, file, commandLineFn: async () => "" }), null);
  // A record for another port is not the server answering here.
  assert.equal(
    await findOwnedLabels({ port: 8099, file, commandLineFn: async () => `/usr/bin/node ${entry}` }),
    null,
  );
});

test("a Labels server left by a Tools from before the record is found by its entry", async () => {
  const file = tmpOwnerFile();
  const entry = path.join("/home/desk/shop-desktop", "labels", "server.mjs");
  const ours = await findOwnedLabels({
    port: 8080,
    file,
    entry,
    commandLineFn: async () => "",
    listProcessesFn: async () => [
      { pid: 10, commandLine: "/usr/bin/firefox" },
      { pid: 4321, commandLine: `/usr/bin/node ${entry}` },
    ],
  });
  assert.equal(ours.pid, 4321);
  assert.equal(ours.version, "");

  // A Labels server run from somewhere else (Desk, a second checkout) is not ours.
  const other = await findOwnedLabels({
    port: 8080,
    file,
    entry,
    listProcessesFn: async () => [{ pid: 77, commandLine: "/usr/bin/node /opt/label-connect/server.mjs" }],
  });
  assert.equal(other, null);
});

test("a Windows command line with backslashes and quotes still matches the record", async () => {
  const file = tmpOwnerFile();
  const entry = "C:\\Users\\Desk\\shop-desktop\\labels\\server.mjs";
  writeOwnerRecord({ pid: 777, port: 8080, entry, version: "1.5.34" }, file);
  const ours = await findOwnedLabels({
    port: 8080,
    file,
    commandLineFn: async () => `"C:\\Program Files\\nodejs\\node.exe" c:/users/desk/shop-desktop/labels/server.mjs`,
  });
  assert.equal(ours.pid, 777);
});

test("startLabelsServer marks an adopted server as ours when the record matches", async () => {
  const file = tmpOwnerFile();
  const handle = await startLabelsServer({
    appRoot: "/tmp/unused",
    ownerFile: file,
    probeFn: async () => true,
    identifyFn: async () => true,
    corsProbeFn: async () => true,
    findOwnedFn: async ({ port, file: seen, entry }) => {
      assert.equal(port, 8080);
      assert.equal(seen, file);
      assert.ok(entry.endsWith(`${path.sep}server.mjs`));
      return { pid: 6001, port: 8080, entry: "/x/labels/server.mjs", version: "1.5.33" };
    },
    spawnFn: () => {
      throw new Error("should not spawn when adopted");
    },
  });
  assert.equal(handle.adopted, true);
  assert.equal(handle.owned, false);
  assert.equal(handle.ours.pid, 6001);
  assert.equal(handle.ownerFile, file);
});

test("startLabelsServer reports stale CORS when nothing Labels-like owns the port", async () => {
  const handle = await startLabelsServer({
    appRoot: path.join(__dirname, ".."),
    ownerFile: tmpOwnerFile(),
    probeFn: async () => true,
    identifyFn: async () => true,
    corsProbeFn: async () => false,
    findOwnedFn: async () => null,
    findLabelsLikeFn: async () => null,
    spawnFn: () => {
      throw new Error("should not spawn");
    },
  });
  assert.equal(handle.ok, true);
  assert.equal(handle.corsStale, true);
  assert.match(handle.reason, /too old for shop Print/i);
});

test("startLabelsServer replaces a foreign Labels process that lacks shop Print CORS", async () => {
  const appRoot = path.join(__dirname, "..");
  const ownerFile = tmpOwnerFile();
  let killed = 0;
  let unitStopped = 0;
  let spawnCalled = false;
  const handle = await startLabelsServer({
    appRoot,
    ownerFile,
    version: "1.5.43",
    probeFn: async () => true,
    identifyFn: async () => true,
    corsProbeFn: async () => false,
    findOwnedFn: async () => null,
    findLabelsLikeFn: async () => ({
      pid: 8_888_888,
      port: 8080,
      entry: "/home/logan/label-connect/server.mjs",
      version: "",
      foreign: true,
    }),
    stopUserLabelsServiceFn: async () => {
      unitStopped += 1;
      return { stopped: true };
    },
    waitUntilDownFn: async () => {
      killed += 1;
      return true;
    },
    waitFn: async () => true,
    ensureDepsFn: () => ({ ok: true, installed: false }),
    spawnFn: () => {
      spawnCalled = true;
      return { pid: 4242, unref() {}, on() {}, kill() {} };
    },
  });
  assert.equal(unitStopped, 1);
  assert.equal(killed, 1);
  assert.equal(spawnCalled, true);
  assert.equal(handle.ok, true);
  assert.equal(handle.owned, true);
  assert.equal(handle.adopted, false);
});

test("startLabelsServer respawns when Tools-owned Labels lacks shop Print CORS", async () => {
  const appRoot = path.join(__dirname, "..");
  const ownerFile = tmpOwnerFile();
  let spawnCalled = false;
  const handle = await startLabelsServer({
    appRoot,
    ownerFile,
    version: "1.5.43",
    probeFn: async () => true,
    identifyFn: async () => true,
    corsProbeFn: async () => false,
    findOwnedFn: async () => ({
      pid: 9_999_999,
      port: 8080,
      entry: labelsServerEntry(path.join(appRoot, "labels")),
      version: "1.5.0",
    }),
    stopUserLabelsServiceFn: async () => ({ stopped: true }),
    waitUntilDownFn: async () => true,
    waitFn: async () => true,
    ensureDepsFn: () => ({ ok: true, installed: false }),
    spawnFn: (bin, args, opts) => {
      spawnCalled = true;
      return { pid: 5150, unref() {}, on() {}, kill() {} };
    },
  });
  assert.equal(spawnCalled, true);
  assert.equal(handle.ok, true);
  assert.equal(handle.owned, true);
  assert.equal(handle.adopted, false);
});

test("stopUserLabelsService skips non-Linux and invokes systemctl --user stop", async () => {
  const { stopUserLabelsService } = require("../src/labels-server");
  const skip = await stopUserLabelsService({ platform: "win32" });
  assert.equal(skip.stopped, false);
  assert.equal(skip.reason, "not-linux");

  let seen;
  const ok = await stopUserLabelsService({
    platform: "linux",
    execFileFn: (bin, args, opts, cb) => {
      seen = { bin, args };
      cb(null, "", "");
    },
  });
  assert.equal(ok.stopped, true);
  assert.equal(seen.bin, "systemctl");
  assert.deepEqual(seen.args, ["--user", "stop", "labels.service"]);
});

test("stopLabelsServer never touches a server Tools did not start", () => {
  const result = stopLabelsServer({ ok: true, owned: false, adopted: true, ours: null, child: null }, { force: true });
  assert.equal(result.stopped, false);
});

test("stopLabelsServer stops a server an earlier Tools started and drops the record", () => {
  const fs = require("node:fs");
  const { spawn } = require("node:child_process");
  const file = tmpOwnerFile();
  const child = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { detached: true, stdio: "ignore" });
  writeOwnerRecord({ pid: child.pid, port: 8080, entry: "/x/labels/server.mjs", version: "1.5.33" }, file);
  return new Promise((resolve, reject) => {
    child.on("exit", () => {
      try {
        assert.equal(fs.existsSync(file), false);
        resolve();
      } catch (error) {
        reject(error);
      }
    });
    const result = stopLabelsServer(
      { ok: true, owned: false, adopted: true, child: null, ownerFile: file, ours: readOwnerRecord(file) },
      { force: true },
    );
    assert.equal(result.stopped, true);
  });
});

test("stopLabelsServer leaves detached Labels running by default", () => {
  const fake = {
    owned: true,
    child: {
      kill() {
        throw new Error("should not kill by default");
      },
    },
  };
  const result = stopLabelsServer(fake, { force: false });
  assert.equal(result.stopped, false);
  assert.match(result.reason, /Desk print/i);
});

test("ensureLabelsDeps skips npm when pdf-lib marker exists", () => {
  const fs = require("node:fs");
  const os = require("node:os");
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bft-labels-"));
  fs.mkdirSync(path.join(tmp, "node_modules", "pdf-lib"), { recursive: true });
  let npmCalls = 0;
  const result = ensureLabelsDeps(tmp, {
    spawnSyncFn: () => {
      npmCalls += 1;
      return { status: 0, stdout: "", stderr: "" };
    },
  });
  assert.deepEqual(result, { ok: true, installed: false });
  assert.equal(npmCalls, 0);
});

test("a program that cannot prove it is our Labels is never used", async () => {
  const appRoot = path.join(__dirname, "..");
  const base = {
    appRoot,
    ownerFile: tmpOwnerFile(),
    corsProbeFn: async () => true,
    findOwnedFn: async () => null,
    waitUntilDownFn: async () => false,
    ensureDepsFn: () => ({ ok: true }),
    stopUserLabelsServiceFn: async () => ({}),
    log: () => {},
  };
  const noSpawn = () => {
    throw new Error("should not spawn");
  };
  for (const findLabelsLikeFn of [async () => null, async () => ({ pid: 8_888_888 })]) {
    const handle = await startLabelsServer({
      ...base,
      probeFn: async () => true,
      identifyFn: async () => false,
      findLabelsLikeFn,
      spawnFn: noSpawn,
    });
    assert.equal(handle.ok, false);
    assert.equal(handle.portTaken, true);
    assert.match(handle.reason, /Another program is using port 8080/);
  }

  // It took the port after we looked and before our own server could.
  let killed = 0;
  const handle = await startLabelsServer({
    ...base,
    probeFn: async () => false,
    identifyFn: async () => false,
    waitFn: async () => true,
    spawnFn: () => ({ pid: 4242, unref() {}, on() {}, kill: () => (killed += 1) }),
  });
  assert.equal(handle.portTaken, true);
  assert.equal(killed, 1);
});

test("an older Labels of this person is replaced once", async () => {
  let down = false;
  const handle = await startLabelsServer({
    appRoot: path.join(__dirname, ".."),
    ownerFile: tmpOwnerFile(),
    probeFn: async () => true,
    identifyFn: async () => down,
    findOwnedFn: async () => null,
    findLabelsLikeFn: async () => ({ pid: 8_888_888 }),
    stopUserLabelsServiceFn: async () => ({}),
    waitUntilDownFn: async () => (down = true),
    waitFn: async () => true,
    ensureDepsFn: () => ({ ok: true }),
    spawnFn: () => ({ pid: 4242, unref() {}, on() {}, kill() {} }),
    log: () => {},
  });
  assert.equal(handle.owned, true);
});

test("only our Labels gives the right proof for this port", async () => {
  const http = require("node:http");
  const { pathToFileURL } = require("node:url");
  const { isOurLabels } = require("../src/labels-server");
  const { labelsProof } = await import(
    pathToFileURL(path.join(__dirname, "..", "labels", "shared", "bridge-secret.mjs")).href
  );
  const secret = "0123456789abcdef".repeat(4);
  assert.equal(
    labelsProof("ab".repeat(16), { localAddress: "127.0.0.1", localPort: 8080 }, secret).proof,
    "797d5ebf8dfa8734ed3e17413a3c9e8f464081068c1a6d018c27bf3a501fad8c",
  );
  assert.equal(labelsProof("a\nb", { localAddress: "127.0.0.1", localPort: 8080 }, secret), null);
  assert.equal(labelsProof("ab".repeat(16), { localAddress: "127.0.0.1", localPort: 8080 }, ""), null);

  let answer = (nonce, socket) => labelsProof(nonce, socket, secret);
  const server = http.createServer((req, res) => {
    const nonce = new URL(req.url, "http://x").searchParams.get("nonce");
    res.end(JSON.stringify(answer(nonce, req.socket)));
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  const ours = (portIsMineFn = () => false) =>
    isOurLabels(`http://127.0.0.1:${port}/`, { secret, portIsMineFn });
  try {
    assert.equal(await ours(), true);
    // Passed on from the real Labels on another port.
    answer = (nonce) => labelsProof(nonce, { localAddress: "127.0.0.1", localPort: port + 1 }, secret);
    assert.equal(await ours(), false);
    answer = () => ({ ok: true });
    assert.equal(await ours(), false);
    assert.equal(await ours(() => true), true, "Linux: the program on the port is ours");
  } finally {
    server.close();
  }
});

test("Linux tells whose program is on the port", () => {
  const { portIsMine } = require("../src/labels-server");
  const row = (local, uid, state = "0A") =>
    `   0: ${local} 00000000:0000 ${state} 00000000:00000000 00:00000000 00000000  ${uid}        0 12345 1`;
  const mine = (tcp, tcp6 = []) =>
    portIsMine(8080, {
      platform: "linux",
      uid: 1000,
      readFileFn: (file) => ["  sl  local_address", ...(file.endsWith("6") ? tcp6 : tcp)].join("\n"),
    });
  const any6 = "0".repeat(32);
  assert.equal(mine([row("0100007F:1F90", 1000)]), true);
  assert.equal(mine([row("0100007F:1F90", 1001)]), false);
  assert.equal(mine([row("0100007F:1F90", 1000, "06")]), false, "not listening");
  assert.equal(mine([row("0100007F:1F91", 1000)]), false);
  assert.equal(mine([row("0100007F:1F90", 1000)], [row(`${any6}:1F90`, 1001)]), false);
  assert.equal(mine([row("0100007F:1F90", 1000)], [row("00000000000000000000000001000000:1F90", 1001)]), true);
  assert.equal(portIsMine(8080, { platform: "win32" }), false);
});
