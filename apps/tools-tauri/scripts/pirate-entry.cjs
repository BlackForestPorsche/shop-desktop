"use strict";
/**
 * Browser bundle entry for Tools Tauri — same mountShellChrome as Electron preload.
 */
const { mountShellChrome } = require("../../../src/shell-chrome.js");
const { resolveIdleIntervalMs } = require("../../../src/idle-fleet.js");

function emit(cmd, payload) {
  try {
    if (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) {
      return window.__TAURI__.core.invoke(cmd, payload || {});
    }
  } catch (_) {}
  return Promise.resolve(null);
}

function listen(event, handler) {
  try {
    if (window.__TAURI__ && window.__TAURI__.event && window.__TAURI__.event.listen) {
      window.__TAURI__.event.listen(event, (e) => handler(e && e.payload));
    }
  } catch (_) {}
}

async function applyPirateImport() {
  // Electron persist:shop localStorage → Tauri WebView. Only fill empty keys.
  try {
    const imp = await emit("pirate_save_import_get");
    if (!imp || !imp.ok) return;
    const storage = window.localStorage;
    if (!storage) return;
    if (imp.save && !storage.getItem("bf-tools-pirate-v1")) {
      storage.setItem("bf-tools-pirate-v1", JSON.stringify(imp.save));
      emit("shell_pirate_status", {
        event: "save-imported",
        reason: String(imp.source || "electron-localstorage").slice(0, 200),
      });
    }
    if (imp.sound && !storage.getItem("bf-tools-pirate-sound")) {
      storage.setItem("bf-tools-pirate-sound", String(imp.sound));
    }
  } catch (_) {}
}

async function bootPirate() {
  if (window.__bfPirateChrome) return;
  await applyPirateImport();

  let idleEnabled = true;
  try {
    const pref = await emit("pirate_idle_pref_get");
    if (pref && pref.enabled === false) idleEnabled = false;
  } catch (_) {}

  let revision = "0.1.0";
  try {
    const info = await emit("tools_revision");
    if (info && info.version) revision = String(info.version);
  } catch (_) {}

  const idleMs =
    typeof window.BF_IDLE_MS === "number"
      ? window.BF_IDLE_MS
      : resolveIdleIntervalMs(
          typeof window.BF_IDLE_MS === "string" ? window.BF_IDLE_MS : undefined,
        );

  const chrome = mountShellChrome({
    idleIntervalMs: idleMs,
    revision,
    idleEnabled,
    onError: (error) => {
      emit("shell_renderer_error", {
        where: "idle-overlay",
        text: String(error && error.stack ? error.stack : error).slice(0, 4000),
      });
    },
    onStatus: (info) => {
      emit("shell_pirate_status", {
        event: String((info && info.event) || "").slice(0, 80),
        reason: String((info && info.reason) || "").slice(0, 200),
      });
    },
    submitPirateScore: (run) => emit("pirate_board_submit", { run: run || {} }),
  });
  window.__bfPirateChrome = chrome;

  listen("shell://launch-pirate", () => {
    try {
      if (chrome && typeof chrome.launchGame === "function") chrome.launchGame();
    } catch (error) {
      emit("shell_renderer_error", {
        where: "launch-pirate",
        text: String(error && error.message ? error.message : error).slice(0, 4000),
      });
    }
  });

  listen("shell://pirate-idle-pref", (payload) => {
    try {
      if (chrome && typeof chrome.setIdleEnabled === "function") {
        chrome.setIdleEnabled(!(payload && payload.enabled === false));
      }
    } catch (_) {}
  });

  // Cap’n Soft / Hard mem pressure → FPS + ambient fleet throttle (same chrome as Electron).
  listen("shell://mem-pressure", (payload) => {
    try {
      if (chrome && typeof chrome.setMemPressure === "function") {
        chrome.setMemPressure(payload && payload.level);
      }
    } catch (_) {}
  });

  try {
    emit("mem_pressure_get").then((snap) => {
      if (chrome && typeof chrome.setMemPressure === "function" && snap && snap.level) {
        chrome.setMemPressure(snap.level);
      }
    });
  } catch (_) {}
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", () => {
    bootPirate().catch(() => {});
  });
} else {
  bootPirate().catch(() => {});
}

