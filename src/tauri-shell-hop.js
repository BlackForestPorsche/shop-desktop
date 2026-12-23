"use strict";

/**
 * Electron → Tauri shell hop (Settings beta toggle + Check for updates path).
 *
 * When Cap’n enables the beta (prefer marker or BF_PREFER_TAURI=1) and the
 * public `tauri-demo` release has assets, Settings can download the Tauri
 * Setup/AppImage, set prefer-tauri-shell, and relaunch via the normal Tools
 * launcher (which then starts Tauri). Toggle off clears the marker → Electron.
 *
 * Does not put secrets in logs. Electron remains default until the marker exists.
 * Does not flip site Downloads / installer default.
 */

const fs = require("node:fs");
const https = require("node:https");
const os = require("node:os");
const path = require("node:path");
const { spawn } = require("node:child_process");
const { widgetSessionDir } = require("./widget-session-path");
const { readMemPressure } = require("./mem-gate");
const { requireSignature, downloadSigned, removeDownload } = require("./release-signature");

const REPO = "BlackForestPorsche/shop-desktop";
const TAG = "tauri-demo";
const WIN_ASSET = "Black.Forest.Tools-Tauri-Setup.exe";
const LINUX_ASSET = "Black.Forest.Tools-Tauri.AppImage";
const PREFER_NAME = "prefer-tauri-shell";

function assetUrl(name) {
  return `https://github.com/${REPO}/releases/download/${TAG}/${name}`;
}

function preferMarkerPath(env = process.env, platform = process.platform) {
  return path.join(widgetSessionDir(env, platform, os.homedir()), PREFER_NAME);
}

function isPreferTauri(env = process.env, platform = process.platform) {
  if (String(env.BF_PREFER_TAURI || "").trim() === "1") return true;
  try {
    return fs.existsSync(preferMarkerPath(env, platform));
  } catch {
    return false;
  }
}

function setPreferTauri(enabled, env = process.env, platform = process.platform) {
  const file = preferMarkerPath(env, platform);
  fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
  if (enabled) {
    fs.writeFileSync(
      file,
      `${JSON.stringify({ enabled: true, at: new Date().toISOString(), tag: TAG }, null, 2)}\n`,
      { mode: 0o600 },
    );
  } else {
    try {
      fs.unlinkSync(file);
    } catch (error) {
      if (!error || error.code !== "ENOENT") throw error;
    }
  }
  return enabled;
}

function hopDownloadDir(env = process.env, platform = process.platform) {
  return path.join(widgetSessionDir(env, platform, os.homedir()), "tauri-hop");
}

function localHopArtifactPath({
  platform = process.platform,
  env = process.env,
  downloadDir,
} = {}) {
  const name = platform === "win32" ? WIN_ASSET : LINUX_ASSET;
  return path.join(downloadDir || hopDownloadDir(env, platform), name);
}

function existingHopArtifact(opts = {}) {
  const dest = localHopArtifactPath(opts);
  try {
    if (fs.existsSync(dest) && fs.statSync(dest).size > 0) return dest;
  } catch {
    // missing / unreadable → treat as absent
  }
  return null;
}

function headOk(url, redirects = 0) {
  return new Promise((resolve) => {
    if (!url.startsWith("https:")) {
      resolve(false);
      return;
    }
    const req = https.request(url, { method: "HEAD", timeout: 12_000 }, (res) => {
      const status = res.statusCode || 0;
      if (status >= 300 && status < 400 && res.headers.location && redirects < 5) {
        res.resume();
        resolve(headOk(res.headers.location, redirects + 1));
        return;
      }
      res.resume();
      resolve(status === 200);
    });
    req.on("error", () => resolve(false));
    req.on("timeout", () => {
      req.destroy();
      resolve(false);
    });
    req.end();
  });
}

async function checkTauriHopAvailable({
  platform = process.platform,
  env = process.env,
} = {}) {
  const name = platform === "win32" ? WIN_ASSET : LINUX_ASSET;
  const url = assetUrl(name);
  const ok = await headOk(url);
  const mem = readMemPressure({ platform, env });
  return {
    available: ok,
    platform,
    tag: TAG,
    asset: name,
    url,
    prefer: isPreferTauri(env, platform),
    mem,
  };
}

function downloadToFile(url, dest, redirects = 0) {
  return new Promise((resolve, reject) => {
    if (!url.startsWith("https:")) {
      reject(new Error("Download refused: the address is not https"));
      return;
    }
    const req = https.get(
      url,
      {
        headers: { "User-Agent": "BlackForestTools-tauri-hop" },
        timeout: 120_000,
      },
      (res) => {
        const status = res.statusCode || 0;
        if (status >= 300 && status < 400 && res.headers.location && redirects < 8) {
          res.resume();
          resolve(downloadToFile(res.headers.location, dest, redirects + 1));
          return;
        }
        if (status !== 200) {
          res.resume();
          reject(new Error(`Download failed HTTP ${status}`));
          return;
        }
        const out = fs.createWriteStream(dest);
        res.pipe(out);
        out.on("finish", () => out.close(() => resolve(dest)));
        out.on("error", reject);
      },
    );
    req.on("error", reject);
    req.on("timeout", () => {
      req.destroy(new Error("Download timed out"));
    });
  });
}

function ensureExecutable(dest, platform = process.platform) {
  if (platform === "win32") return;
  try {
    fs.chmodSync(dest, 0o755);
  } catch {
    // best effort
  }
}

/**
 * Download the Tauri installer/AppImage into the Tools data dir and set prefer marker.
 * Reuses a prior local download when present so the Settings toggle works offline.
 * Caller relaunches via blackforest-tools.sh / launch-tools so :8788 is released.
 */
async function prepareTauriHop({
  platform = process.platform,
  env = process.env,
  downloadDir,
  forceDownload = false,
  force = false,
  check = checkTauriHopAvailable,
  download = downloadToFile,
  publicKey,
  isValid,
} = {}) {
  const hop = await check({ platform, env });
  // Refuse hop under hard swap/RAM pressure unless Cap’n forces ignore.
  if (!force && hop.mem && hop.mem.pressure === "hard") {
    return {
      ok: false,
      reason: "mem_pressure_hard",
      detail: hop.mem.summary,
      hop,
    };
  }
  const dir = downloadDir || hopDownloadDir(env, platform);
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  const dest = localHopArtifactPath({ platform, env, downloadDir: dir });
  let reused = !forceDownload ? existingHopArtifact({ platform, env, downloadDir: dir }) : null;
  if (reused) {
    try {
      await requireSignature(reused, path.basename(reused), { publicKey, isValid });
    } catch {
      // From before signatures were needed, or damaged. Get it again.
      removeDownload(reused);
      reused = null;
    }
  }
  if (reused) {
    ensureExecutable(reused, platform);
    setPreferTauri(true, env, platform);
    return {
      ok: true,
      dest: reused,
      hop: { ...hop, available: true, reused: true },
    };
  }
  if (!hop.available) {
    return { ok: false, reason: "tauri_assets_missing", hop };
  }
  await downloadSigned(hop.url, dest, { download, publicKey, isValid });
  ensureExecutable(dest, platform);
  setPreferTauri(true, env, platform);
  return { ok: true, dest, hop };
}

/**
 * After prefer marker is set, start the downloaded AppImage (Linux) or Setup (Windows).
 * Windows Setup is interactive — spawn and let the user finish; Linux AppImage can exec.
 */
function launchHopArtifact(dest, { platform = process.platform } = {}) {
  if (!dest || !fs.existsSync(dest)) {
    throw new Error("Tauri hop artifact missing");
  }
  if (platform === "win32") {
    const child = spawn(dest, [], { detached: true, stdio: "ignore", windowsHide: false });
    child.unref();
    return { mode: "windows-setup" };
  }
  const child = spawn(dest, [], { detached: true, stdio: "ignore" });
  child.unref();
  return { mode: "linux-appimage" };
}

module.exports = {
  TAG,
  WIN_ASSET,
  LINUX_ASSET,
  PREFER_NAME,
  assetUrl,
  preferMarkerPath,
  isPreferTauri,
  setPreferTauri,
  hopDownloadDir,
  localHopArtifactPath,
  existingHopArtifact,
  checkTauriHopAvailable,
  prepareTauriHop,
  downloadToFile,
  headOk,
  launchHopArtifact,
  readMemPressure,
};
