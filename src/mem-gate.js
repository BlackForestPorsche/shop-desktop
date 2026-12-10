"use strict";

/**
 * Host memory / swap pressure gate for Electron → Tauri hop.
 * logan-a8 freeze happened under ~11Gi swap used; prefer staying on Electron.
 * Override: BF_TAURI_IGNORE_MEM_GATE=1
 */

const fs = require("node:fs");

const HARD_SWAP_USED_KB = 4 * 1024 * 1024; // 4 GiB
const HARD_AVAIL_KB = 768 * 1024; // 768 MiB
const WARN_SWAP_USED_KB = 1024 * 1024; // 1 GiB
const WARN_AVAIL_KB = 2 * 1024 * 1024; // 2 GiB

function ignoreGate(env = process.env) {
  const v = String(env.BF_TAURI_IGNORE_MEM_GATE || "").trim();
  return v === "1" || v.toLowerCase() === "true";
}

function parseMeminfo(text) {
  const get = (key) => {
    const re = new RegExp(`^${key}:\\s+(\\d+)`, "m");
    const m = text.match(re);
    return m ? Number(m[1]) : 0;
  };
  return {
    memAvailableKb: get("MemAvailable"),
    memTotalKb: get("MemTotal"),
    swapTotalKb: get("SwapTotal"),
    swapFreeKb: get("SwapFree"),
  };
}

function classify({ memAvailableKb, swapUsedKb }, env = process.env) {
  if (ignoreGate(env)) return "ok";
  if (swapUsedKb >= HARD_SWAP_USED_KB || memAvailableKb < HARD_AVAIL_KB) return "hard";
  if (swapUsedKb >= WARN_SWAP_USED_KB || memAvailableKb < WARN_AVAIL_KB) return "warn";
  return "ok";
}

/**
 * @returns {{ ok: boolean, pressure: 'ok'|'warn'|'hard', summary: string, memAvailableKb: number, swapUsedKb: number, memTotalKb: number, swapTotalKb: number }}
 */
function readMemPressure({ env = process.env, platform = process.platform } = {}) {
  if (platform !== "linux") {
    return {
      ok: true,
      pressure: "ok",
      summary: "mem-gate skipped (non-linux)",
      memAvailableKb: 0,
      swapUsedKb: 0,
      memTotalKb: 0,
      swapTotalKb: 0,
    };
  }
  let text = "";
  try {
    text = fs.readFileSync("/proc/meminfo", "utf8");
  } catch {
    return {
      ok: true,
      pressure: "ok",
      summary: "mem-gate: /proc/meminfo unreadable",
      memAvailableKb: 0,
      swapUsedKb: 0,
      memTotalKb: 0,
      swapTotalKb: 0,
    };
  }
  const parsed = parseMeminfo(text);
  const swapUsedKb = Math.max(0, parsed.swapTotalKb - parsed.swapFreeKb);
  const pressure = classify(
    { memAvailableKb: parsed.memAvailableKb, swapUsedKb },
    env,
  );
  const summary = `pressure=${pressure} MemAvailable=${Math.floor(parsed.memAvailableKb / 1024)}MiB MemTotal=${Math.floor(parsed.memTotalKb / 1024)}MiB SwapUsed=${Math.floor(swapUsedKb / 1024)}MiB/${Math.floor(parsed.swapTotalKb / 1024)}MiB`;
  return {
    ok: pressure !== "hard",
    pressure,
    summary,
    memAvailableKb: parsed.memAvailableKb,
    swapUsedKb,
    memTotalKb: parsed.memTotalKb,
    swapTotalKb: parsed.swapTotalKb,
  };
}

module.exports = {
  readMemPressure,
  classify,
  parseMeminfo,
  HARD_SWAP_USED_KB,
  HARD_AVAIL_KB,
};
