"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { PAGE_LIFE_MS, writeSignInPage } = require("../src/sign-in-page");

const LINK = "https://shop.example/api/widget/session/handoff/abc?next=/parts&x=1";

test("the sign-in page holds the link, is private, and old ones are removed", (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "bf-sign-in-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const first = writeSignInPage(LINK, { dirs: [path.join(dir, "missing"), dir] });
  assert.equal(path.dirname(first), dir);
  assert.equal(first.includes("abc"), false);
  const html = fs.readFileSync(first, "utf8");
  assert.match(html, /content="0;url=https:\/\/shop\.example\/api\/widget\/session\/handoff\/abc\?next=\/parts&#38;x=1"/);
  if (process.platform !== "win32") {
    assert.equal(fs.statSync(first).mode & 0o777, 0o600);
  }
  const old = new Date(Date.now() - PAGE_LIFE_MS * 2);
  fs.utimesSync(first, old, old);
  const second = writeSignInPage(`https://shop.example/"><script>`, { dirs: [dir] });
  assert.equal(fs.existsSync(first), false);
  assert.equal(fs.readFileSync(second, "utf8").includes("<script>"), false);
});

test("the script form takes the link on stdin and prints the path", (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "bf-sign-in-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const run = spawnSync(process.execPath, [path.join(__dirname, "..", "src", "sign-in-page.js"), dir], {
    input: LINK,
    encoding: "utf8",
  });
  assert.equal(run.status, 0, run.stderr);
  assert.match(fs.readFileSync(run.stdout, "utf8"), /handoff\/abc/);
});
