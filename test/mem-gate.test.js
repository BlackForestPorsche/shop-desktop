"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const {
  classify,
  parseMeminfo,
  HARD_SWAP_USED_KB,
  HARD_AVAIL_KB,
  readMemPressure,
} = require("../src/mem-gate");

test("parseMeminfo reads sample", () => {
  const sample = `MemTotal:       14400000 kB
MemAvailable:    900000 kB
SwapTotal:      23000000 kB
SwapFree:       12000000 kB
`;
  const p = parseMeminfo(sample);
  assert.equal(p.memAvailableKb, 900_000);
  assert.equal(p.swapTotalKb, 23_000_000);
  assert.equal(p.swapFreeKb, 12_000_000);
});

test("classify hard/warn/ok", () => {
  assert.equal(
    classify({ memAvailableKb: 2 * 1024 * 1024, swapUsedKb: HARD_SWAP_USED_KB }, {}),
    "hard",
  );
  assert.equal(
    classify({ memAvailableKb: HARD_AVAIL_KB - 1, swapUsedKb: 0 }, {}),
    "hard",
  );
  assert.equal(
    classify({ memAvailableKb: 3 * 1024 * 1024, swapUsedKb: 2 * 1024 * 1024 }, {}),
    "warn",
  );
  assert.equal(
    classify({ memAvailableKb: 4 * 1024 * 1024, swapUsedKb: 100 }, {}),
    "ok",
  );
  assert.equal(
    classify(
      { memAvailableKb: 100, swapUsedKb: HARD_SWAP_USED_KB },
      { BF_TAURI_IGNORE_MEM_GATE: "1" },
    ),
    "ok",
  );
});

test("readMemPressure returns shape", () => {
  const snap = readMemPressure({ platform: "linux" });
  assert.ok(["ok", "warn", "hard"].includes(snap.pressure));
  assert.equal(typeof snap.summary, "string");
  assert.equal(typeof snap.ok, "boolean");
});
