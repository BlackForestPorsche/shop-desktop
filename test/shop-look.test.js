"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

const {
  DESK_POINTERS,
  PRINTER_POLICY,
  STEP_IDS,
  shopLookSteps,
  shopLookConfirmDetail,
  shopLookResultDetail,
  scriptPathForPlatform,
  applyShopLook,
} = require("../src/shop-look");
const { buildAppMenuTemplate } = require("../src/app-menu");
const { shopLookConfirmDetail: dialogConfirm, shopLookResultDetail: dialogResult } = require("../src/dialog-copy");

const ROOT = path.join(__dirname, "..");

test("shop look plan covers wallpaper, printers, autostart, desk on Windows and Linux", () => {
  for (const platform of ["win32", "linux"]) {
    const steps = shopLookSteps(platform);
    assert.deepEqual(
      steps.map((s) => s.id),
      STEP_IDS,
    );
    assert.ok(steps.every((s) => s.title && s.detail));
  }
  assert.match(PRINTER_POLICY.summary, /HP9130e/);
  assert.match(PRINTER_POLICY.summary, /DYMO|LabelWriter/i);
  assert.match(DESK_POINTERS.downloads, /downloads/);
  assert.match(DESK_POINTERS.chromiumZip, /Desk-chromium\.zip/);
});

test("confirm copy is explicit and excludes boot logo / covert framing", () => {
  const text = shopLookConfirmDetail("win32");
  assert.match(text, /explicit|one-shot|Apply|shop look/i);
  assert.match(text, /Boot logo|Plymouth/i);
  assert.match(text, /out of scope/i);
  assert.doesNotMatch(text, /silently|without asking|covert/i);
  assert.equal(dialogConfirm("linux"), shopLookConfirmDetail("linux"));
});

test("result detail lists step outcomes", () => {
  const detail = shopLookResultDetail([
    { id: "wallpaper", title: "Wallpaper", ok: true, message: "set" },
    { id: "printers", title: "Printers", ok: false, message: "DYMO was default", hint: "Use HP9130e" },
  ]);
  assert.match(detail, /Wallpaper/);
  assert.match(detail, /Printers/);
  assert.match(detail, /HP9130e|Desk/i);
  assert.equal(dialogResult([{ id: "x", title: "X", ok: true, message: "ok" }]).includes("X"), true);
});

test("script paths point at repo one-shots", () => {
  assert.equal(scriptPathForPlatform(ROOT, "win32"), path.join(ROOT, "scripts", "apply-shop-look.ps1"));
  assert.equal(scriptPathForPlatform(ROOT, "linux"), path.join(ROOT, "scripts", "apply-shop-look.sh"));
  assert.ok(fs.existsSync(scriptPathForPlatform(ROOT, "win32")));
  assert.ok(fs.existsSync(scriptPathForPlatform(ROOT, "linux")));
});

test("Settings menu exposes Apply shop look when wired", () => {
  let called = 0;
  const template = buildAppMenuTemplate({
    onShopHome() {},
    onBack() {},
    onForward() {},
    onReload() {},
    onHardReload() {},
    onCheckSiteUpdates() {},
    onCheckAppUpdates() {},
    onApplyShopLook() {
      called += 1;
    },
    onLaunchPirateGame() {},
    onPirateLeaderboard() {},
    onLabelsStatus() {},
    onRestartLabels() {},
    onOpenFirefoxSignedIn() {},
    onLockShop() {},
    onOpenInBrowser() {},
    onAbout() {},
  });
  const settings = template.find((item) => item.label === "Settings");
  const item = settings.submenu.find((entry) => entry.label === "Apply shop look…");
  assert.ok(item);
  assert.match(item.toolTip || "", /one-shot|wallpaper|Desk/i);
  item.click();
  assert.equal(called, 1);
  const bare = buildAppMenuTemplate({
    onShopHome() {},
    onBack() {},
    onForward() {},
    onReload() {},
    onHardReload() {},
    onCheckSiteUpdates() {},
    onCheckAppUpdates() {},
    onLaunchPirateGame() {},
    onPirateLeaderboard() {},
    onLabelsStatus() {},
    onRestartLabels() {},
    onOpenFirefoxSignedIn() {},
    onLockShop() {},
    onOpenInBrowser() {},
    onAbout() {},
  });
  assert.ok(
    !bare
      .find((entry) => entry.label === "Settings")
      .submenu.some((entry) => entry.label === "Apply shop look…"),
  );
});

test("applyShopLook invokes the platform script with --yes/--Json and parses JSON results", () => {
  const calls = [];
  const fake = (command, args, opts) => {
    calls.push({ command, args, opts });
    return {
      status: 0,
      stdout:
        'noise\n{"ok":true,"cancelled":false,"results":[{"id":"autostart","title":"Autostart","ok":true,"message":"on","hint":""}]}\n',
      stderr: "",
    };
  };
  const win = applyShopLook({
    root: ROOT,
    platform: "win32",
    spawnSyncFn: fake,
    yes: true,
  });
  assert.equal(win.ok, true);
  assert.equal(win.results[0].id, "autostart");
  assert.equal(calls[0].command, "powershell.exe");
  assert.ok(calls[0].args.includes("-Yes"));
  assert.ok(calls[0].args.includes("-Json"));

  const linux = applyShopLook({
    root: ROOT,
    platform: "linux",
    spawnSyncFn: fake,
    yes: true,
  });
  assert.equal(linux.ok, true);
  assert.equal(calls[1].command, "bash");
  assert.ok(calls[1].args.includes("--yes"));
  assert.ok(calls[1].args.includes("--json"));
});

test("Linux apply-shop-look.sh --yes writes desk pointers and skips plymouth", () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "bft-shop-look-"));
  const script = path.join(ROOT, "scripts", "apply-shop-look.sh");
  const result = spawnSync("bash", [script, "--yes", "--json", "--skip-autostart"], {
    encoding: "utf8",
    env: {
      ...process.env,
      HOME: home,
      XDG_STATE_HOME: path.join(home, ".local", "state"),
      XDG_CONFIG_HOME: path.join(home, ".config"),
    },
  });
  assert.equal(result.status, 0, result.stderr || result.stdout);
  assert.doesNotMatch(result.stdout + result.stderr, /plymouth-set-default|mkinitcpio|boot logo applied/i);
  const pointer = path.join(home, ".local", "state", "blackforest-tools", "desk-policy-pointers.txt");
  assert.ok(fs.existsSync(pointer), "desk pointers file missing");
  const text = fs.readFileSync(pointer, "utf8");
  assert.match(text, /Desk/);
  assert.match(text, /8788/);
  const jsonLine = result.stdout
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.startsWith("{") && line.includes('"results"'))
    .pop();
  assert.ok(jsonLine);
  const payload = JSON.parse(jsonLine);
  assert.equal(payload.ok, true);
  assert.ok(payload.results.some((row) => row.id === "desk" && row.ok));
  assert.ok(payload.results.some((row) => row.id === "wallpaper"));
  fs.rmSync(home, { recursive: true, force: true });
});

test("Windows apply-shop-look.ps1 source is explicit and skips boot logo", () => {
  const src = fs.readFileSync(path.join(ROOT, "scripts", "apply-shop-look.ps1"), "utf8");
  assert.match(src, /Apply shop look/);
  assert.match(src, /Boot logo out of scope/i);
  assert.match(src, /enable-tools-autostart\.ps1/);
  assert.match(src, /HP9130e/);
  assert.match(src, /desk-policy-pointers/);
  assert.match(src, /-Yes/);
  assert.doesNotMatch(src, /bcdedit|bootmgr|plymouth/i);
});
