"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const {
  parseSemver,
  compareSemver,
  versionFromReleaseAssetName,
  pickPortableAsset,
  cleanUpdateEnv,
  markPendingNpmInstall,
  clearPendingNpmInstall,
  hasPendingNpmInstall,
  pendingNpmFlagPath,
  linuxRelaunchSpec,
  defaultDeskCheckoutRoots,
  isShopDesktopRemoteUrl,
  resolveGitUpdateRoot,
  relaunchAfterGitUpdate,
  checkoutElectronPath,
  checkShellUpdate,
  pickSetupAsset,
  pickInstallerAsset,
  windowsRelaunchSpec,
  gitConfigArgs,
  resolveGitBin,
  PENDING_NPM_FLAG,
} = require("../src/shell-update");

test("parseSemver reads dotted versions from free text", () => {
  assert.equal(parseSemver("1.2.3").raw, "1.2.3");
  assert.equal(parseSemver("Black Forest Tools-Portable-1.1.0.exe").raw, "1.1.0");
  assert.equal(parseSemver("no version here"), null);
});

test("compareSemver orders versions", () => {
  assert.equal(compareSemver("1.1.0", "1.0.0"), 1);
  assert.equal(compareSemver("1.0.0", "1.1.0"), -1);
  assert.equal(compareSemver("1.0.0", "1.0.0"), 0);
});

test("versionFromReleaseAssetName prefers the portable build version", () => {
  assert.equal(
    versionFromReleaseAssetName("Black.Forest.Tools-Portable-1.1.0.exe"),
    "1.1.0",
  );
});

test("pickSetupAsset prefers git Setup.exe over Portable", () => {
  const asset = pickSetupAsset([
    { name: "notes.txt", browser_download_url: "https://example/notes" },
    {
      name: "Black.Forest.Tools-Portable-1.1.0.exe",
      browser_download_url: "https://example/portable",
    },
    {
      name: "Black.Forest.Tools-Setup.exe",
      browser_download_url: "https://example/setup",
    },
  ]);
  assert.equal(asset.browser_download_url, "https://example/setup");
});

test("pickPortableAsset prefers Setup over Portable (Portable is dead)", () => {
  const asset = pickPortableAsset([
    { name: "notes.txt", browser_download_url: "https://example/notes" },
    {
      name: "Black.Forest.Tools-Portable-1.1.0.exe",
      browser_download_url: "https://example/portable",
    },
    {
      name: "Black.Forest.Tools-Setup.exe",
      browser_download_url: "https://example/setup",
    },
  ]);
  assert.equal(asset.browser_download_url, "https://example/setup");
});

test("cleanUpdateEnv drops skip-download and platform overrides", () => {
  const cleaned = cleanUpdateEnv({
    PATH: "/usr/bin",
    ELECTRON_SKIP_BINARY_DOWNLOAD: "1",
    ELECTRON_RUN_AS_NODE: "1",
    npm_config_platform: "win32",
    npm_config_arch: "x64",
    KEEP_ME: "yes",
  });
  assert.equal(cleaned.KEEP_ME, "yes");
  assert.equal(cleaned.PATH, "/usr/bin");
  assert.equal(cleaned.ELECTRON_SKIP_BINARY_DOWNLOAD, undefined);
  assert.equal(cleaned.ELECTRON_RUN_AS_NODE, undefined);
  assert.equal(cleaned.npm_config_platform, undefined);
  assert.equal(cleaned.npm_config_arch, undefined);
  assert.equal(cleaned.npm_config_ignore_scripts, "false");
});

test("pending npm flag marks deferred post-update install", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "bf-shell-update-"));
  try {
    assert.equal(hasPendingNpmInstall(root), false);
    markPendingNpmInstall(root);
    assert.equal(hasPendingNpmInstall(root), true);
    assert.equal(path.basename(pendingNpmFlagPath(root)), PENDING_NPM_FLAG);
    clearPendingNpmInstall(root);
    assert.equal(hasPendingNpmInstall(root), false);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("linuxRelaunchSpec points at the menu launcher", () => {
  const root = path.join(__dirname, "..");
  const spec = linuxRelaunchSpec(root);
  assert.ok(spec);
  assert.equal(spec.execPath, "/bin/bash");
  assert.match(spec.args[0], /blackforest-tools\.sh$/);
});

test("isShopDesktopRemoteUrl accepts github clone URLs", () => {
  assert.equal(
    isShopDesktopRemoteUrl("https://github.com/BlackForestPorsche/shop-desktop.git"),
    true,
  );
  assert.equal(
    isShopDesktopRemoteUrl("git@github.com:BlackForestPorsche/shop-desktop.git"),
    true,
  );
  assert.equal(
    isShopDesktopRemoteUrl("https://github.com/BlackForestPorsche/other.git"),
    false,
  );
});

test("defaultDeskCheckoutRoots prefers BF_SHOP_DESKTOP_ROOT then ~/shop-desktop", () => {
  const roots = defaultDeskCheckoutRoots({
    home: "/home/logan",
    envRoot: "/custom/shop-desktop",
  });
  assert.deepEqual(roots, ["/custom/shop-desktop", path.join("/home/logan", "shop-desktop")]);
});

test("resolveGitUpdateRoot prefers the running root when it has a shop-desktop remote", () => {
  const running = "/desk/shop-desktop";
  const other = "/home/logan/shop-desktop";
  const chosen = resolveGitUpdateRoot(running, {
    deskRoots: [other],
    hasRemote: (root) => root === running,
  });
  assert.equal(chosen, path.resolve(running));
});

test("resolveGitUpdateRoot falls back to the Setup desk checkout", () => {
  const portableAsar = "/tmp/portable-app";
  const desk = "/home/logan/shop-desktop";
  const chosen = resolveGitUpdateRoot(portableAsar, {
    deskRoots: [desk],
    hasRemote: (root) => root === path.resolve(desk),
  });
  assert.equal(chosen, path.resolve(desk));
});

test("resolveGitUpdateRoot returns null when no git remote exists (true portable)", () => {
  assert.equal(
    resolveGitUpdateRoot("/tmp/portable", {
      deskRoots: ["/tmp/missing-desk"],
      hasRemote: () => false,
    }),
    null,
  );
});

test("relaunchAfterGitUpdate uses the Linux launcher", () => {
  const root = path.join(__dirname, "..");
  let seen = null;
  const mode = relaunchAfterGitUpdate(root, {
    runningRoot: root,
    packaged: false,
    platform: "linux",
    relaunchApp: (opts) => {
      seen = opts;
    },
  });
  assert.equal(mode, "linux-launcher");
  assert.equal(seen.execPath, "/bin/bash");
  assert.match(seen.args[0], /blackforest-tools\.sh$/);
});

test("windowsRelaunchSpec points at launch-tools.vbs via wscript", () => {
  const root = path.join(__dirname, "..");
  const spec = windowsRelaunchSpec(root, {
    systemRoot: "C:\\Windows",
    exists: (p) =>
      p === path.join(root, "scripts", "launch-tools.vbs") ||
      p === path.win32.join("C:\\Windows", "System32", "wscript.exe"),
  });
  assert.ok(spec);
  assert.match(spec.execPath.replace(/\\/g, "/"), /wscript\.exe$/i);
  assert.equal(spec.args[0], "//nologo");
  assert.match(spec.args[1].replace(/\\/g, "/"), /launch-tools\.vbs$/);
});

test("relaunchAfterGitUpdate uses the Windows VBS launcher (never bare electron)", () => {
  const gitRoot = "C:\\Users\\desk\\shop-desktop";
  const vbs = path.join(gitRoot, "scripts", "launch-tools.vbs");
  const wscript = path.win32.join("C:\\Windows", "System32", "wscript.exe");
  let spawned = null;
  const mode = relaunchAfterGitUpdate(gitRoot, {
    runningRoot: gitRoot,
    packaged: false,
    platform: "win32",
    exists: (p) => p === vbs || p === wscript,
    spawnDetached: (execPath, args, opts) => {
      spawned = { execPath, args, opts };
    },
    relaunchApp: () => {
      throw new Error("should not app.relaunch on Windows when VBS exists");
    },
  });
  assert.equal(mode, "windows-launcher");
  assert.equal(spawned.execPath, wscript);
  assert.deepEqual(spawned.args, ["//nologo", vbs]);
  assert.equal(spawned.opts.cwd, gitRoot);
});

test("relaunchAfterGitUpdate falls back to checkout electron when VBS is missing", () => {
  const gitRoot = "/Users/desk/shop-desktop";
  const electronBin = checkoutElectronPath(gitRoot, "win32");
  let spawned = null;
  const mode = relaunchAfterGitUpdate(gitRoot, {
    runningRoot: "/tmp/portable-asar",
    packaged: true,
    platform: "win32",
    exists: (p) => p === electronBin,
    spawnDetached: (execPath, args, opts) => {
      spawned = { execPath, args, opts };
    },
    relaunchApp: () => {
      throw new Error("should not app.relaunch Portable");
    },
  });
  assert.equal(mode, "checkout-electron");
  assert.equal(spawned.execPath, electronBin);
  assert.deepEqual(spawned.args, [gitRoot]);
});

test("checkShellUpdate prefers git in place even when packaged=true", async () => {
  const root = path.join(__dirname, "..");
  const info = await checkShellUpdate({
    root,
    // Newer than any published release, so a current checkout stays on git
    // instead of being replaced by the Windows installer download.
    currentVersion: "99.0.0",
    packaged: true,
    deskRoots: [],
  });
  assert.equal(info.mode, "git");
  assert.equal(path.resolve(info.root), path.resolve(root));
  assert.equal(typeof info.available, "boolean");
});

test("checkShellUpdate offers Portable release only without a git remote", async () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bf-portable-only-"));
  try {
    const info = await checkShellUpdate({
      root: tmp,
      currentVersion: "0.0.1",
      packaged: true,
      deskRoots: [],
    });
    assert.equal(info.mode, "release");
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test("gitConfigArgs clears a stale GitHub token and trusts the checkout", () => {
  const args = gitConfigArgs("/tmp/shop desktop");
  assert.ok(args.includes("safe.directory=*"));
  assert.ok(args.includes("credential.helper="));
  assert.ok(args.includes("http.https://github.com/.extraheader="));
  assert.ok(args.some((arg) => arg.startsWith("safe.directory=/tmp/shop desktop")));
});

test("resolveGitBin finds Git for Windows when PATH is stale", () => {
  const exe = "C:\\Program Files\\Git\\cmd\\git.exe";
  assert.equal(
    resolveGitBin({
      platform: "win32",
      env: { ProgramFiles: "C:\\Program Files", Path: "" },
      exists: (candidate) => candidate === exe,
    }),
    exe,
  );
  assert.equal(resolveGitBin({ platform: "linux" }), "git");
});

test("pickInstallerAsset prefers git Setup over packaged installer", () => {
  const setupFirst = pickInstallerAsset([
    { name: "Black.Forest.Tools-Portable-1.5.32.exe" },
    { name: "Black Forest Tools-Packaged-Installer-1.5.32.exe" },
    { name: "Black.Forest.Tools-Setup.exe" },
  ]);
  assert.equal(setupFirst.name, "Black.Forest.Tools-Setup.exe");
});

test("pickInstallerAsset falls back to the packaged installer exe", () => {
  const asset = pickInstallerAsset([
    { name: "Black.Forest.Tools-Portable-1.5.32.exe" },
    { name: "Black.Forest.Tools-Packaged-Installer-1.5.32.exe" },
  ]);
  assert.equal(asset.name, "Black.Forest.Tools-Packaged-Installer-1.5.32.exe");
});

test("checkShellUpdate asks for a restart when the folder moved after launch", async () => {
  const launched = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  const next = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  const info = await checkShellUpdate({
    root: "/tmp/desk-tools",
    currentVersion: "1.5.31",
    deskRoots: [],
    launchedSha: launched,
    hasRemote: () => true,
    checkGit: async () => ({
      mode: "git",
      available: false,
      current: next,
      upstream: next,
    }),
  });
  assert.equal(info.mode, "git");
  assert.equal(info.available, true);
  assert.equal(info.restartOnly, true);
});

test("checkShellUpdate reports the published release when git fetch throws", async () => {
  const info = await checkShellUpdate({
    root: "/tmp/desk-tools",
    currentVersion: "1.5.31",
    packaged: true,
    deskRoots: [],
    hasRemote: () => true,
    checkGit: async () => {
      throw new Error("Authentication failed for https://github.com/BlackForestPorsche/shop-desktop.git");
    },
    checkRelease: async (version, opts) => {
      assert.equal(version, "1.5.31");
      assert.equal(opts.preferInstaller, true);
      return {
        mode: "release",
        available: true,
        currentVersion: version,
        remoteVersion: "1.5.33",
        assetName: "Black.Forest.Tools-Packaged-Installer-1.5.33.exe",
      };
    },
  });
  assert.equal(info.mode, "release");
  assert.equal(info.available, true);
  assert.equal(info.remoteVersion, "1.5.33");
  assert.match(info.gitError, /Authentication failed/);
});

test("packaged Windows install sees a newer release when the git folder is already current", async () => {
  const info = await checkShellUpdate({
    root: "/tmp/desk-tools",
    currentVersion: "1.5.31",
    packaged: true,
    deskRoots: [],
    hasRemote: () => true,
    checkGit: async () => ({
      mode: "git",
      available: false,
      current: "cccccccccccccccccccccccccccccccccccccccc",
      upstream: "cccccccccccccccccccccccccccccccccccccccc",
    }),
    checkRelease: async (_version, opts) => {
      assert.equal(opts.preferInstaller, true);
      return {
        mode: "release",
        available: true,
        remoteVersion: "1.5.33",
        assetName: "Black.Forest.Tools-Packaged-Installer-1.5.33.exe",
      };
    },
  });
  assert.equal(info.mode, "release");
  assert.equal(info.available, true);
  assert.equal(info.remoteVersion, "1.5.33");
});

test("a stale GitHub extraheader no longer hides the published release", async () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bf-stale-token-"));
  try {
    const git = (args) => {
      const result = spawnSync("git", ["-C", tmp, ...args], {
        encoding: "utf8",
        env: { ...process.env, GIT_TERMINAL_PROMPT: "0" },
      });
      assert.equal(result.status, 0, result.stderr || result.stdout);
    };
    git(["init"]);
    git(["config", "user.email", "desk@example.com"]);
    git(["config", "user.name", "Desk"]);
    fs.writeFileSync(path.join(tmp, "README"), "x\n");
    git(["add", "README"]);
    git(["commit", "-m", "init"]);
    git(["remote", "add", "origin", "https://github.com/BlackForestPorsche/shop-desktop.git"]);
    const token = Buffer.from("x:badtoken").toString("base64");
    git(["config", "--local", "http.https://github.com/.extraheader", `AUTHORIZATION: basic ${token}`]);
    const info = await checkShellUpdate({
      root: tmp,
      currentVersion: "1.5.31",
      packaged: false,
      deskRoots: [],
    });
    // Without the header clear, fetch throws and the check never sees main.
    assert.equal(info.available, true);
    if (info.mode === "git") {
      assert.notEqual(info.current, info.upstream);
    } else {
      assert.equal(info.mode, "release");
      assert.equal(compareSemver(info.remoteVersion, "1.5.31") > 0, true);
    }
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test("hasShopDesktopRemote accepts a real origin remote", () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bf-git-remote-"));
  try {
    const git = (args) => {
      const result = spawnSync("git", ["-C", tmp, ...args], {
        encoding: "utf8",
        env: { ...process.env, GIT_TERMINAL_PROMPT: "0" },
      });
      assert.equal(result.status, 0, result.stderr || result.stdout);
    };
    git(["init"]);
    git(["remote", "add", "origin", "https://github.com/BlackForestPorsche/shop-desktop.git"]);
    const { hasShopDesktopRemote } = require("../src/shell-update");
    assert.equal(hasShopDesktopRemote(tmp), true);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test("an update installs packages only when it changed what npm installs", () => {
  const { changesNeedNpmInstall } = require("../src/shell-update");
  assert.equal(changesNeedNpmInstall(["src/main.js", "assets/widget.html", "README.md"]), false);
  assert.equal(changesNeedNpmInstall([]), false);
  assert.equal(changesNeedNpmInstall(["package.json"]), true);
  assert.equal(changesNeedNpmInstall(["src/main.js", "package-lock.json"]), true);
  assert.equal(changesNeedNpmInstall(["labels/package.json"]), true);
  assert.equal(changesNeedNpmInstall(["labels/package-lock.json"]), true);
  assert.equal(changesNeedNpmInstall(["scripts/postinstall-electron.js"]), true);
  assert.equal(changesNeedNpmInstall(["labels/server.mjs"]), false);
});

function fakeUpdateRun({ changed, platform, packagesReady = true }) {
  const { applyGitUpdate } = require("../src/shell-update");
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "bft-apply-"));
  const calls = [];
  let npmRuns = 0;
  let shortcutRuns = 0;
  const steps = [];
  const sha = (ch) => ch.repeat(40);
  const tip = sha("b");
  const result = applyGitUpdate(root, {
    platform,
    runGitFn: async (args) => {
      calls.push(args.join(" "));
      if (args[0] === "rev-parse" && args[1] === "HEAD") {
        // Before land: feature tip; after checkout -B: main tip.
        const landed = calls.some((c) => c.startsWith("checkout -B"));
        return landed ? tip : sha("a");
      }
      if (args[0] === "rev-parse" && args[1] === "origin/main") return tip;
      if (args[0] === "diff") return changed.join("\n");
      return "";
    },
    runNpmFn: async () => {
      npmRuns += 1;
    },
    packagesReadyFn: () => packagesReady,
    // Tests run on Linux CI; never invoke real Windows taskkill.
    stopHoldersFn: async () => ({ stopped: [] }),
    refreshShortcutsFn: async () => {
      shortcutRuns += 1;
      return { ran: true, ok: true };
    },
    onStep: (step) => steps.push(step),
  });
  return result.then((value) => ({
    value,
    calls,
    npmRuns: () => npmRuns,
    shortcutRuns: () => shortcutRuns,
    steps,
    root,
    tip,
  }));
}

test("applying an update never blocks: it awaits git and skips npm for code-only changes", async () => {
  const run = await fakeUpdateRun({ changed: ["src/main.js"], platform: "win32" });
  assert.deepEqual(run.calls, [
    "rev-parse HEAD",
    "fetch --quiet origin main",
    "rev-parse origin/main",
    "checkout -B main origin/main",
    "rev-parse HEAD",
    `diff --name-only ${"a".repeat(40)} HEAD`,
  ]);
  assert.equal(run.npmRuns(), 0);
  assert.equal(run.shortcutRuns(), 1);
  assert.equal(run.value.applied, true);
  assert.equal(run.value.npmInstalled, false);
  assert.deepEqual(run.steps, ["download", "shortcuts"]);
});

test("refreshWindowsShortcuts runs install-windows.ps1 -NoAutostart on win32", () => {
  const { refreshWindowsShortcuts } = require("../src/shell-update");
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "bft-refresh-"));
  const script = path.join(root, "scripts", "install-windows.ps1");
  fs.mkdirSync(path.dirname(script), { recursive: true });
  fs.writeFileSync(script, "# test");
  const calls = [];
  const result = refreshWindowsShortcuts(root, {
    platform: "win32",
    exists: (p) => p === script,
    spawnSyncFn: (file, args, opts) => {
      calls.push({ file, args, cwd: opts && opts.cwd });
      return { status: 0, stderr: "" };
    },
  });
  assert.equal(result.ran, true);
  assert.equal(result.ok, true);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].file, "powershell.exe");
  assert.ok(calls[0].args.includes("-NoAutostart"));
  assert.ok(calls[0].args.some((a) => String(a).endsWith("install-windows.ps1")));
});

test("applyGitUpdate lands origin/main even from a feature branch tip", async () => {
  const { applyGitUpdate, normalizeSha } = require("../src/shell-update");
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "bft-land-"));
  const feature = "8".repeat(40);
  const mainTip = "4".repeat(40);
  const calls = [];
  let onMain = false;
  const value = await applyGitUpdate(root, {
    platform: "linux",
    runGitFn: async (args) => {
      calls.push(args.join(" "));
      if (args[0] === "rev-parse" && args[1] === "HEAD") {
        return onMain ? mainTip : feature;
      }
      if (args[0] === "rev-parse" && args[1] === "origin/main") return mainTip;
      if (args[0] === "checkout" && args[1] === "-B") {
        onMain = true;
        return "";
      }
      if (args[0] === "diff") return "src/shell-update.js";
      return "";
    },
    packagesReadyFn: () => true,
  });
  assert.equal(value.applied, true);
  assert.ok(calls.includes("checkout -B main origin/main"));
  assert.equal(normalizeSha(mainTip), mainTip);
  assert.ok(onMain);
});

test("applying an update on Windows defers npm when the manifests changed", async () => {
  const run = await fakeUpdateRun({ changed: ["package-lock.json"], platform: "win32" });
  assert.equal(run.npmRuns(), 0);
  assert.equal(run.shortcutRuns(), 1);
  assert.equal(run.value.npmInstalled, false);
  assert.equal(run.value.deferredNpm, true);
  assert.equal(hasPendingNpmInstall(run.root), true);
  assert.deepEqual(run.steps, ["download", "shortcuts"]);
});

test("applying an update on Linux leaves the package install to the launcher", async () => {
  const run = await fakeUpdateRun({ changed: ["package.json"], platform: "linux" });
  assert.equal(run.npmRuns(), 0);
  assert.equal(run.value.deferredNpm, true);
  assert.equal(hasPendingNpmInstall(run.root), true);

  const codeOnly = await fakeUpdateRun({ changed: ["src/main.js"], platform: "linux" });
  assert.equal(codeOnly.value.deferredNpm, false);
  assert.equal(hasPendingNpmInstall(codeOnly.root), false);
});

test("applying an update defers npm when packages are missing on Windows", async () => {
  const run = await fakeUpdateRun({ changed: ["src/main.js"], platform: "win32", packagesReady: false });
  assert.equal(run.npmRuns(), 0);
  assert.equal(run.value.deferredNpm, true);
  assert.equal(hasPendingNpmInstall(run.root), true);
});

test("a failed checkout to main tip stops the update before anything is installed", async () => {
  const { applyGitUpdate } = require("../src/shell-update");
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "bft-apply-"));
  let npmRuns = 0;
  await assert.rejects(
    applyGitUpdate(root, {
      platform: "win32",
      stopHoldersFn: async () => ({ stopped: [] }),
      runGitFn: async (args) => {
        if (args[0] === "checkout") {
          throw new Error("error: Your local changes to the following files would be overwritten by checkout");
        }
        if (args[0] === "rev-parse") return "a".repeat(40);
        return "";
      },
      runNpmFn: async () => {
        npmRuns += 1;
      },
    }),
    /local changes|checkout/i,
  );
  assert.equal(npmRuns, 0);
});
