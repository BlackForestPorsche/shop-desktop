"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

const ROOT = path.join(__dirname, "..");
const INSTALL = path.join(ROOT, "scripts", "install-labels-service.sh");

test("install-labels-service.sh writes unit aimed at vendored labels/server.mjs", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bft-labels-svc-"));
  const env = {
    ...process.env,
    HOME: home,
    XDG_CONFIG_HOME: path.join(home, ".config"),
    PATH: process.env.PATH,
  };
  const result = spawnSync("bash", [INSTALL, "--no-start"], { env, encoding: "utf8" });
  assert.equal(result.status, 0, result.stderr || result.stdout);

  const unit = path.join(home, ".config", "systemd", "user", "labels.service");
  assert.ok(fs.existsSync(unit), "labels.service missing");
  const text = fs.readFileSync(unit, "utf8");
  assert.match(text, /labels\/server\.mjs/);
  assert.doesNotMatch(text, /label-connect\/server\.mjs/);
  assert.match(text, /LABELS_PORT=8080/);
  assert.match(text, /WantedBy=default\.target/);

  fs.rmSync(home, { recursive: true, force: true });
});

test("install-manjaro.sh installs labels.service from vendored tree", () => {
  const src = fs.readFileSync(path.join(ROOT, "scripts", "install-manjaro.sh"), "utf8");
  assert.match(src, /install-labels-service\.sh/);
});
