"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { renameWithRetry, unlinkWithRetry } = require("../src/fs-atomic");

const failing = (code, times) => {
  let calls = 0;
  const change = () => {
    calls += 1;
    if (calls <= times) throw Object.assign(new Error(code), { code });
  };
  return { change, calls: () => calls };
};
const sleep = () => {};

test("a file that another program holds open is deleted once it is free", () => {
  const busy = failing("EBUSY", 3);
  unlinkWithRetry("x", { unlink: busy.change, sleep });
  assert.equal(busy.calls(), 4);
});

test("a missing file counts as deleted, and a lasting error is thrown", () => {
  const missing = failing("ENOENT", 1);
  unlinkWithRetry("x", { unlink: missing.change, sleep });
  assert.equal(missing.calls(), 1);
  assert.throws(() => unlinkWithRetry("x", { unlink: failing("EPERM", 99).change, sleep }), /EPERM/);
});

test("rename keeps its retry and gives up at once on other errors", () => {
  const busy = failing("EPERM", 2);
  renameWithRetry("a", "b", { rename: busy.change, sleep });
  assert.equal(busy.calls(), 3);
  const other = failing("ENOSPC", 9);
  assert.throws(() => renameWithRetry("a", "b", { rename: other.change, sleep }), /ENOSPC/);
  assert.equal(other.calls(), 1);
});
