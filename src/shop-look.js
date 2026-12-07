"use strict";

/**
 * Explicit “Apply shop look” for Black Forest–owned desks.
 * One-shot / button-triggered only — never a background service.
 * Boot logo / Plymouth is out of scope.
 */

const path = require("node:path");
const { spawnSync } = require("node:child_process");

const PRODUCT = "Black Forest Tools";

const DESK_POINTERS = {
  downloads: "https://shop.blackforestautomotive.com/downloads",
  deskPrivacy: "https://shop.blackforestautomotive.com/desk-privacy",
  firefoxHub: "https://addons.mozilla.org/developers/",
  chromiumZip:
    "https://github.com/BlackForestPorsche/label-connect/releases/latest/download/Black.Forest.Desk-chromium.zip",
  amoSelfDistNote:
    "Firefox Desk: install the Mozilla-signed Hub XPI on the real default profile (Hub → Install from File). Do not load Temporary Add-on.",
  chromiumNote:
    "Chrome / Edge Desk: load the unpacked chromium zip from Downloads (or force-install the CWS ID for the shop OU when ready).",
  bridgeNote:
    "Desk talks to Tools on 127.0.0.1:8788 and Labels on 127.0.0.1:8080 — keep Tools running on the desk.",
};

const PRINTER_POLICY = {
  preferredDefaultNames: [
    "HP9130e",
    "HP OfficeJet Pro 9130e",
    "HP OfficeJet Pro 9130e series",
    "OfficeJet Pro 9130e",
  ],
  neverDefaultPattern: /dymo|labelwriter|label.?writer/i,
  summary:
    "Office default printer stays the HP OfficeJet Pro 9130e (HP9130e). DYMO LabelWriter is Labels-only — never the OS default.",
};

const STEP_IDS = ["wallpaper", "printers", "autostart", "desk"];

function shopLookSteps(platform = process.platform) {
  const win = platform === "win32";
  return [
    {
      id: "wallpaper",
      title: "Wallpaper",
      detail: win
        ? "Set the desktop wallpaper to the Black Forest shop look (brand wallpaper under assets/)."
        : "A8 / Manjaro: prefer the Roadster slideshow when ~/Desktop/Roadster exists; otherwise leave a pointer. Does not touch Plymouth / boot logo.",
    },
    {
      id: "printers",
      title: "Printers",
      detail: PRINTER_POLICY.summary,
    },
    {
      id: "autostart",
      title: "Autostart",
      detail: `${PRODUCT} starts at login (Startup / Run on Windows; systemd --user + XDG on Linux). No new always-on services.`,
    },
    {
      id: "desk",
      title: "Desk policy pointers",
      detail:
        "Write Desk install / policy pointers for Firefox Hub and Chrome/Edge. Does not force-install the extension.",
    },
  ];
}

function shopLookConfirmDetail(platform = process.platform) {
  const steps = shopLookSteps(platform);
  return [
    `This applies the Black Forest shop look on this computer.`,
    `It is explicit and one-shot — nothing runs in the background after it finishes.`,
    `Boot logo / Plymouth is out of scope.`,
    "",
    "It will:",
    ...steps.map((step) => `• ${step.title} — ${step.detail}`),
    "",
    "Continue only on Black Forest–owned shop machines.",
  ].join("\n");
}

function shopLookResultDetail(results = []) {
  if (!Array.isArray(results) || results.length === 0) {
    return "No shop-look steps reported.";
  }
  const lines = ["Shop look apply finished.", ""];
  for (const row of results) {
    const mark = row.ok ? "✓" : "•";
    lines.push(`${mark} ${row.title || row.id}: ${row.message || (row.ok ? "ok" : "needs attention")}`);
    if (row.hint) lines.push(`  ${row.hint}`);
  }
  lines.push(
    "",
    "Desk install is still a person at the desk (Hub / unpacked zip) — see the pointers file if one was written.",
  );
  return lines.join("\n");
}

function scriptPathForPlatform(root, platform = process.platform) {
  if (platform === "win32") {
    return path.join(root, "scripts", "apply-shop-look.ps1");
  }
  return path.join(root, "scripts", "apply-shop-look.sh");
}

/**
 * Run the platform one-shot after the user confirmed in the UI.
 * @returns {{ ok: boolean, results: Array<object>, raw: string, code: number|null }}
 */
function applyShopLook({
  root,
  platform = process.platform,
  spawnSyncFn = spawnSync,
  yes = true,
} = {}) {
  if (!root) {
    return { ok: false, results: [], raw: "Missing app root", code: null };
  }
  const script = scriptPathForPlatform(root, platform);
  let command;
  let args;
  if (platform === "win32") {
    command = "powershell.exe";
    args = [
      "-NoProfile",
      "-ExecutionPolicy",
      "Bypass",
      "-File",
      script,
      ...(yes ? ["-Yes"] : []),
      "-Json",
    ];
  } else {
    command = "bash";
    args = [script, ...(yes ? ["--yes"] : []), "--json"];
  }

  const child = spawnSyncFn(command, args, {
    cwd: root,
    encoding: "utf8",
    windowsHide: true,
    timeout: 120_000,
  });

  const raw = `${child.stdout || ""}${child.stderr || ""}`.trim();
  let results = [];
  const jsonLine = String(child.stdout || "")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.startsWith("{") && line.includes('"results"'))
    .pop();
  if (jsonLine) {
    try {
      const parsed = JSON.parse(jsonLine);
      if (Array.isArray(parsed.results)) results = parsed.results;
    } catch {
      // keep raw text for the dialog
    }
  }

  const code = typeof child.status === "number" ? child.status : null;
  const ok = code === 0;
  if (results.length === 0 && raw) {
    results = [{ id: "apply", title: "Apply", ok, message: raw.slice(0, 500) }];
  }
  return { ok, results, raw, code };
}

module.exports = {
  PRODUCT,
  DESK_POINTERS,
  PRINTER_POLICY,
  STEP_IDS,
  shopLookSteps,
  shopLookConfirmDetail,
  shopLookResultDetail,
  scriptPathForPlatform,
  applyShopLook,
};
