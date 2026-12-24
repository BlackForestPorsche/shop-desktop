"use strict";

const { contextBridge, ipcRenderer } = require("electron");
const { mountShellChrome } = require("./shell-chrome");
const { resolveIdleIntervalMs } = require("./idle-fleet");
const { looksLikeLockRequest } = require("./lock-detect");
const { ensureBridgeSecret } = require("./desk-bridge-auth");

contextBridge.exposeInMainWorld("blackForestTools", {
  checkForDesktopUpdates: () => ipcRenderer.invoke("shell:check-updates"),
});

function requestUrl(input) {
  if (typeof input === "string") return input;
  if (input && typeof input.url === "string") return input.url;
  try {
    return String(input);
  } catch {
    return "";
  }
}

function isLabelsApi(url) {
  try {
    const parsed = new URL(String(url || ""), "http://127.0.0.1");
    const host = parsed.hostname.replace(/^\[|\]$/g, "");
    return (
      (host === "127.0.0.1" || host === "localhost" || host === "::1") && parsed.pathname.startsWith("/api/")
    );
  } catch {
    return false;
  }
}

/** Shop Print in this window sends the local Labels secret. Never logs it. */
function withLabelsSecret(input, init) {
  const url = requestUrl(input);
  if (!isLabelsApi(url)) return [input, init];
  let secret = "";
  try {
    secret = ensureBridgeSecret();
  } catch {
    secret = "";
  }
  if (!secret) return [input, init];
  const headers = new Headers((init && init.headers) || (input && input.headers) || undefined);
  headers.set("x-blackforest-bridge-secret", secret);
  if (typeof input === "string" || !input) {
    return [input, { ...(init || {}), headers }];
  }
  return [new Request(input, { ...(init || {}), headers }), undefined];
}

function isShopUrl(url) {
  return /shop\.blackforestautomotive\.com/i.test(String(url || ""));
}

function bodyText(body) {
  if (body == null) return "";
  if (typeof body === "string") return body;
  if (typeof URLSearchParams !== "undefined" && body instanceof URLSearchParams) {
    return body.toString();
  }
  return "";
}

/** Capture person+PIN from unlock POST so main can mint widget-session.json. */
function maybeReportUnlockCreds(url, method, body) {
  if (String(method || "GET").toUpperCase() !== "POST" || !isShopUrl(url)) {
    return;
  }
  try {
    if (looksLikeLockRequest(url, method, bodyText(body))) {
      ipcRenderer.send("shop-lock");
      return;
    }
  } catch {
    // ignore
  }
  const text = bodyText(body);
  if (!text || text.indexOf("pin") === -1 || text.indexOf("person") === -1) {
    return;
  }
  ipcRenderer.send("shop-unlock-creds", text);
}

/**
 * Capture unlock / widget-session JSON so main writes
 * ~/.local/share/blackforest-tools/widget-session.json and force-exchanges
 * bf_shop_gate into the Electron jar (Tools SPA unlock).
 * Desk roles include widgetToken; also accept token+expiresAt and unlock-ok shapes.
 */
function maybeReportUnlock(text) {
  if (typeof text !== "string" || !text) {
    return;
  }
  const hasWidget = text.indexOf("widgetToken") !== -1 && text.indexOf("widgetExpiresAt") !== -1;
  const hasToken =
    text.indexOf('"token"') !== -1 &&
    text.indexOf("expiresAt") !== -1 &&
    (text.indexOf("person") !== -1 || text.indexOf("role") !== -1);
  // unlockShop success without widgetToken (mint failed) still needs SPA/Desk sync.
  const hasUnlockOk =
    (text.indexOf('"ok":true') !== -1 || text.indexOf('"ok": true') !== -1) &&
    text.indexOf("person") !== -1 &&
    (text.indexOf("until") !== -1 || text.indexOf("kind") !== -1 || text.indexOf("mustChange") !== -1);
  if (!hasWidget && !hasToken && !hasUnlockOk) {
    return;
  }
  ipcRenderer.send("shop-unlock-json", text);
}

function maybeReportLockResponse(url, method, text) {
  if (String(method || "GET").toUpperCase() !== "POST" || !isShopUrl(url)) {
    return;
  }
  if (looksLikeLockRequest(url, method, "")) {
    ipcRenderer.send("shop-lock");
    return;
  }
  // URL alone may not carry lockShop when body was empty — check response shape.
  const bareOk =
    typeof text === "string" &&
    (/^\s*\{\s*"ok"\s*:\s*true\s*\}\s*$/.test(text) ||
      /^\s*\{\s*"ok"\s*:\s*true\s*,\s*"result"\s*:\s*\{\s*"ok"\s*:\s*true\s*\}\s*\}\s*$/.test(text));
  if (bareOk && /lockShop/i.test(String(url || ""))) {
    ipcRenderer.send("shop-lock");
  }
}

const originalFetch = window.fetch.bind(window);
window.fetch = async (...args) => {
  const signed = withLabelsSecret(args[0], args[1]);
  args[0] = signed[0];
  if (signed[1] !== undefined) args[1] = signed[1];
  const input = args[0];
  const init = args[1] || {};
  const url = requestUrl(input);
  const method = init.method || (input && input.method) || "GET";
  try {
    maybeReportUnlockCreds(url, method, init.body);
  } catch {
    // ignore
  }
  const response = await originalFetch(...args);
  try {
    const clone = response.clone();
    const contentType = clone.headers.get("content-type") || "";
    if (contentType.includes("json") || contentType.includes("text") || !contentType) {
      clone
        .text()
        .then((text) => {
          try {
            maybeReportLockResponse(url, method, text);
          } catch {
            // ignore
          }
          maybeReportUnlock(text);
        })
        .catch(() => {});
    }
  } catch {
    // ignore
  }
  return response;
};

const xhrOpen = XMLHttpRequest.prototype.open;
const xhrSend = XMLHttpRequest.prototype.send;
XMLHttpRequest.prototype.open = function openPatched(method, url, ...rest) {
  this.__bfMethod = method;
  this.__bfUrl = url;
  return xhrOpen.call(this, method, url, ...rest);
};
XMLHttpRequest.prototype.send = function sendPatched(...args) {
  try {
    maybeReportUnlockCreds(this.__bfUrl, this.__bfMethod, args[0]);
  } catch {
    // ignore
  }
  this.addEventListener("load", function onLoad() {
    try {
      maybeReportLockResponse(this.__bfUrl, this.__bfMethod, this.responseText);
    } catch {
      // ignore
    }
    try {
      maybeReportUnlock(this.responseText);
    } catch {
      // ignore
    }
  });
  return xhrSend.apply(this, args);
};

function reportShellError(where, error) {
  try {
    const text = error && error.stack ? error.stack : String(error);
    ipcRenderer.send("shell:renderer-error", { where, text: String(text).slice(0, 4000) });
  } catch {
    // ignore
  }
}

function reportPirateStatus(event, reason) {
  try {
    ipcRenderer.send("shell:pirate-status", {
      event: String(event || "").slice(0, 80),
      reason: String(reason || "").slice(0, 200),
    });
  } catch {
    // ignore
  }
}

async function readPirateIdleEnabled() {
  try {
    const pref = await ipcRenderer.invoke("shell:pirate-idle-pref");
    return !(pref && pref.enabled === false);
  } catch {
    return true;
  }
}

async function boot() {
  // Idle fleet only — Check for updates lives in Settings → Check for updates.
  // BF_IDLE_MS (ms) shortens the interval for QA; unset → 5 minutes.
  // The overlay is optional chrome: if it cannot mount, the shop window still loads.
  // Settings → Pirate idle overlay (default ON) can disable ambient spawn on weaker PCs.
  let chrome = null;
  const idleEnabled = await readPirateIdleEnabled();
  try {
    chrome = mountShellChrome({
      idleIntervalMs: resolveIdleIntervalMs(process.env.BF_IDLE_MS),
      revision: require("../package.json").version,
      idleEnabled,
      onError: (error) => reportShellError("idle-overlay", error),
      onStatus: (info) => reportPirateStatus(info && info.event, info && info.reason),
      submitPirateScore: (run) => ipcRenderer.invoke("shell:pirate-board", run),
    });
  } catch (error) {
    reportShellError("mount-shell-chrome", error);
    reportPirateStatus("mount-aborted", error && error.message ? error.message : String(error));
  }
  function afterPaint() {
    return new Promise((resolve) => {
      try {
        requestAnimationFrame(() => {
          requestAnimationFrame(() => resolve());
        });
      } catch {
        setTimeout(resolve, 32);
      }
    });
  }

  async function runPirateLaunch(source) {
    try {
      reportPirateStatus("launch-requested", source || "ipc");
      if (!chrome) {
        reportPirateStatus("launch-aborted", "chrome-not-mounted");
        return;
      }
      if (typeof chrome.launchGame !== "function") {
        reportPirateStatus("launch-aborted", "launchGame-missing");
        return;
      }
      const result = chrome.launchGame();
      // launchGame returns { ok, reason }; tolerate a legacy boolean.
      if (result && typeof result === "object") {
        if (!result.ok) {
          reportPirateStatus("launch-aborted", result.reason || "unknown");
          return;
        }
        // Windows can report 0×0 before the first paint; re-pin and wait two frames.
        if (typeof chrome.refreshLayout === "function") chrome.refreshLayout();
        await afterPaint();
        if (typeof chrome.refreshLayout === "function") chrome.refreshLayout();
        if (typeof chrome.isOverlayVisible === "function" && !chrome.isOverlayVisible()) {
          if (typeof chrome.dismissOverlay === "function") chrome.dismissOverlay();
          reportPirateStatus("launch-aborted", "overlay-not-visible");
          return;
        }
        reportPirateStatus("launch-ok", result.reason || "ok");
        return;
      }
      if (!result) reportPirateStatus("launch-aborted", "launchGame-false");
      else reportPirateStatus("launch-ok", "legacy-true");
    } catch (error) {
      reportShellError("launch-pirate", error);
      reportPirateStatus("launch-aborted", error && error.message ? error.message : String(error));
    }
  }

  // Settings → Launch pirate game (main sends this; never fired by idle or page code).
  ipcRenderer.on("shell:launch-pirate", () => {
    runPirateLaunch("ipc").catch((error) => reportShellError("launch-pirate", error));
  });

  // Settings → Pirate idle overlay checkbox.
  ipcRenderer.on("shell:pirate-idle-pref", (_event, payload) => {
    try {
      if (chrome && typeof chrome.setIdleEnabled === "function") {
        chrome.setIdleEnabled(!(payload && payload.enabled === false));
      }
    } catch (error) {
      reportShellError("pirate-idle-pref", error);
    }
  });
}

window.addEventListener("error", (event) => {
  const source = String((event && event.filename) || "");
  if (/shell-chrome|idle-|preload/i.test(source)) {
    reportShellError("window-error", event.error || event.message);
  }
});

function startBoot() {
  boot().catch((error) => reportShellError("boot", error));
}

if (document.readyState === "loading") {
  window.addEventListener("DOMContentLoaded", startBoot, { once: true });
} else {
  startBoot();
}
