"use strict";

const { spawn, spawnSync, execFile } = require("node:child_process");
const fs = require("node:fs");
const https = require("node:https");
const os = require("node:os");
const path = require("node:path");
const { readGitTip } = require("./revision");
const { downloadSigned, removeDownload } = require("./release-signature");
const {
  ensureElectronBinary,
  ensureLauncherScriptsExecutable,
  cleanEnv: cleanElectronEnv,
} = require("../scripts/electron-binary");

function cleanUpdateEnv(env = process.env) {
  return { ...cleanElectronEnv(env), npm_config_ignore_scripts: "false" };
}

function assertRuntimeReady(root) {
  const runtime = ensureElectronBinary(root);
  if (!runtime.ok && runtime.state !== "missing-package") {
    throw new Error(
      "npm install finished but the window runtime is not ready. Run: bash scripts/ensure-electron.sh",
    );
  }
  return runtime;
}

const DEFAULT_REPO = "BlackForestPorsche/shop-desktop";
const DEFAULT_BRANCH = "main";
/** Written by applyGitUpdate; launcher runs npm install after Electron has quit. */
const PENDING_NPM_FLAG = ".bf-pending-npm";

function appRootFromMain(mainDir = __dirname) {
  return path.join(mainDir, "..");
}

function pendingNpmFlagPath(root) {
  return path.join(root, PENDING_NPM_FLAG);
}

function isGitInstall(root) {
  try {
    return fs.existsSync(path.join(root, ".git"));
  } catch {
    return false;
  }
}

/**
 * Standard desk checkouts created by Setup / bootstrap / install-linux-desk.sh.
 * Portable leftovers should prefer these over downloading another Portable ZIP/exe.
 */
function defaultDeskCheckoutRoots({
  home = process.env.USERPROFILE || process.env.HOME || os.homedir(),
  envRoot = process.env.BF_SHOP_DESKTOP_ROOT,
} = {}) {
  const roots = [];
  if (envRoot && String(envRoot).trim()) roots.push(path.resolve(String(envRoot).trim()));
  if (home) roots.push(path.join(home, "shop-desktop"));
  return roots;
}

function isShopDesktopRemoteUrl(url) {
  const text = String(url || "").trim();
  if (!text) return false;
  return /(?:^|[/:])BlackForestPorsche\/shop-desktop(?:\.git)?(?:\/|$)/i.test(text);
}

/** Local-only: does this checkout have an origin that points at shop-desktop? */
function hasShopDesktopRemote(root, { remote = "origin" } = {}) {
  if (!isGitInstall(root)) return false;
  try {
    const url = runGit(root, ["remote", "get-url", remote]);
    return isShopDesktopRemoteUrl(url);
  } catch {
    return false;
  }
}

/**
 * Prefer an in-place git update root whenever one exists — even if this process is a
 * packaged/Portable binary. Portable download is only for true portable bootstrap
 * (no usable shop-desktop git remote nearby).
 */
function resolveGitUpdateRoot(
  root,
  {
    deskRoots = defaultDeskCheckoutRoots(),
    hasRemote = hasShopDesktopRemote,
  } = {},
) {
  const candidates = [];
  if (root) candidates.push(path.resolve(root));
  for (const desk of deskRoots) {
    if (!desk) continue;
    const resolved = path.resolve(desk);
    if (!candidates.includes(resolved)) candidates.push(resolved);
  }
  for (const candidate of candidates) {
    if (hasRemote(candidate)) return candidate;
  }
  return null;
}

function parseSemver(text) {
  if (typeof text !== "string") return null;
  const match = text.match(/(\d+)\.(\d+)\.(\d+)/);
  if (!match) return null;
  return {
    raw: `${match[1]}.${match[2]}.${match[3]}`,
    parts: [Number(match[1]), Number(match[2]), Number(match[3])],
  };
}

function compareSemver(a, b) {
  const left = typeof a === "string" ? parseSemver(a) : a;
  const right = typeof b === "string" ? parseSemver(b) : b;
  if (!left || !right) return 0;
  for (let i = 0; i < 3; i++) {
    if (left.parts[i] > right.parts[i]) return 1;
    if (left.parts[i] < right.parts[i]) return -1;
  }
  return 0;
}

function versionFromReleaseAssetName(name) {
  const parsed = parseSemver(name || "");
  return parsed ? parsed.raw : null;
}

/**
 * Git Setup exe from CI (Black.Forest.Tools-Setup.exe). Primary Windows desk
 * install — Portable is dead; never prefer it for update/repair downloads.
 */
function pickSetupAsset(assets) {
  if (!Array.isArray(assets)) return null;
  return (
    assets.find((asset) =>
      /^Black\.Forest\.Tools-Setup\.exe$/i.test(String(asset.name || "").trim()),
    ) ||
    assets.find(
      (asset) =>
        /setup\.exe$/i.test(asset.name || "") &&
        !/portable|packaged-installer|tauri|remove-reinstall/i.test(asset.name || ""),
    ) ||
    null
  );
}

function pickPortableAsset(assets) {
  if (!Array.isArray(assets)) return null;
  // Prefer Setup for any "give me an exe" caller; Portable is bootstrap-only leftover.
  const setup = pickSetupAsset(assets);
  if (setup) return setup;
  const portable = assets.find((asset) =>
    /portable/i.test(asset.name || "") && /\.exe$/i.test(asset.name || ""),
  );
  return portable || assets.find((asset) => /\.exe$/i.test(asset.name || "")) || null;
}

/** NSIS packaged installer (version in the file name) — secondary to git Setup. */
function pickInstallerAsset(assets) {
  if (!Array.isArray(assets)) return null;
  return (
    pickSetupAsset(assets) ||
    assets.find(
      (asset) =>
        /packaged-installer/i.test(asset.name || "") && /\.exe$/i.test(asset.name || ""),
    ) ||
    null
  );
}

function runNpmInstall(root, { env = cleanUpdateEnv() } = {}) {
  const npm = process.platform === "win32" ? "npm.cmd" : "npm";
  const install = spawnSync(npm, ["install"], {
    cwd: root,
    encoding: "utf8",
    timeout: 600_000,
    env,
    // Node refuses to spawn .cmd files directly on Windows (EINVAL since 20.12).
    shell: process.platform === "win32",
    windowsHide: true,
  });
  if (install.error) throw install.error;
  if (install.status !== 0) {
    const detail = (install.stderr || install.stdout || "").trim();
    throw new Error(detail || "npm install failed after pulling the update");
  }
  assertRuntimeReady(root);
  return { ok: true };
}

function markPendingNpmInstall(root) {
  fs.writeFileSync(pendingNpmFlagPath(root), `${new Date().toISOString()}\n`, "utf8");
}

function clearPendingNpmInstall(root) {
  try {
    fs.unlinkSync(pendingNpmFlagPath(root));
  } catch (error) {
    if (error && error.code !== "ENOENT") throw error;
  }
}

function hasPendingNpmInstall(root) {
  return fs.existsSync(pendingNpmFlagPath(root));
}

/**
 * Finish a deferred post-update npm install (called from the Linux launcher after
 * Electron has exited so the running binary is not overwritten mid-flight).
 */
function finishPendingNpmInstall(root, { env = cleanUpdateEnv() } = {}) {
  if (!hasPendingNpmInstall(root)) {
    assertRuntimeReady(root);
    return { ran: false };
  }
  runNpmInstall(root, { env });
  clearPendingNpmInstall(root);
  return { ran: true };
}

/**
 * Never let git stop to ask for credentials in a window-less process.
 * A stale Git Credential Manager token or `gh auth setup-git` extraheader
 * makes `git fetch` fail on a public repo (the other Windows desk, with no
 * saved token, still fetches). Command-line config below clears that header.
 */
function gitEnv(env = process.env) {
  return { ...env, GIT_TERMINAL_PROMPT: "0", GCM_INTERACTIVE: "never" };
}

/**
 * Config that must win over a desk's global/local git setup:
 * - safe.directory: Setup run as admin owns %USERPROFILE%\shop-desktop, and
 *   git then refuses every command ("dubious ownership").
 * - credential.helper empty: drop a saved GitHub login so a public fetch
 *   stays anonymous.
 * - extraheader empty: `gh auth setup-git` stores a Basic token that GitHub
 *   rejects after it expires, and git does not fall back to anonymous.
 */
function gitConfigArgs(root) {
  const dir = path.resolve(root || "").replace(/\\/g, "/");
  return [
    "-c",
    "safe.directory=*",
    "-c",
    `safe.directory=${dir}`,
    "-c",
    "credential.helper=",
    "-c",
    "http.https://github.com/.extraheader=",
  ];
}

/**
 * Electron started from a login shortcut often has a PATH from before Git
 * was installed. Git for Windows still lives under Program Files.
 */
function resolveGitBin({
  platform = process.platform,
  env = process.env,
  exists = fs.existsSync,
} = {}) {
  if (platform !== "win32") return "git";
  const pathValue = env.Path || env.PATH || "";
  const candidates = [];
  for (const dir of String(pathValue).split(";")) {
    if (!dir.trim()) continue;
    candidates.push(path.win32.join(dir.trim(), "git.exe"));
  }
  const programFiles = env.ProgramFiles || "C:\\Program Files";
  const programFilesX86 = env["ProgramFiles(x86)"] || "C:\\Program Files (x86)";
  const localAppData = env.LOCALAPPDATA || "";
  candidates.push(path.win32.join(programFiles, "Git", "cmd", "git.exe"));
  candidates.push(path.win32.join(programFiles, "Git", "bin", "git.exe"));
  candidates.push(path.win32.join(programFilesX86, "Git", "cmd", "git.exe"));
  if (localAppData) {
    candidates.push(path.win32.join(localAppData, "Programs", "Git", "cmd", "git.exe"));
  }
  for (const candidate of candidates) {
    try {
      if (exists(candidate)) return candidate;
    } catch {
      // try the next well-known location
    }
  }
  return "git";
}

function normalizeSha(value) {
  const text = String(value || "").trim().toLowerCase();
  return /^[0-9a-f]{40}$/.test(text) ? text : "";
}

/**
 * Async git for the background update check. A synchronous `git fetch` on Electron's
 * main thread freezes the whole window (Windows "Not responding") for as long as the
 * network or a credential prompt takes.
 */
function runGitAsync(root, args, { timeoutMs = 60_000 } = {}) {
  return new Promise((resolve, reject) => {
    execFile(
      resolveGitBin(),
      ["-C", root, ...gitConfigArgs(root), ...args],
      { encoding: "utf8", timeout: timeoutMs, windowsHide: true, env: gitEnv() },
      (error, stdout, stderr) => {
        if (error) {
          const detail = String(stderr || stdout || "").trim();
          reject(detail ? new Error(detail) : error);
          return;
        }
        resolve(String(stdout || "").trim());
      },
    );
  });
}

function runGit(root, args) {
  const result = spawnSync(resolveGitBin(), ["-C", root, ...gitConfigArgs(root), ...args], {
    encoding: "utf8",
    timeout: 120_000,
    windowsHide: true,
    env: gitEnv(),
  });
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    const detail = (result.stderr || result.stdout || "").trim();
    throw new Error(detail || `git ${args.join(" ")} failed`);
  }
  return (result.stdout || "").trim();
}

function fetchJson(url) {
  return new Promise((resolve, reject) => {
    const request = https.get(
      url,
      {
        headers: {
          Accept: "application/vnd.github+json",
          "User-Agent": "BlackForestTools-shell-update",
          "X-GitHub-Api-Version": "2022-11-28",
        },
      },
      (response) => {
        const status = response.statusCode || 0;
        if (status >= 300 && status < 400 && response.headers.location) {
          response.resume();
          resolve(fetchJson(response.headers.location));
          return;
        }
        const chunks = [];
        response.on("data", (chunk) => chunks.push(chunk));
        response.on("end", () => {
          const body = Buffer.concat(chunks).toString("utf8");
          if (status !== 200) {
            reject(new Error(`GitHub answered ${status}`));
            return;
          }
          try {
            resolve(JSON.parse(body));
          } catch (error) {
            reject(error);
          }
        });
      },
    );
    request.on("error", reject);
    request.setTimeout(15_000, () => {
      request.destroy(new Error("Timed out checking for app updates"));
    });
  });
}

function downloadToFile(url, destPath, redirects = 0) {
  return new Promise((resolve, reject) => {
    if (redirects > 5) {
      reject(new Error("Too many redirects downloading Setup"));
      return;
    }
    const request = https.get(
      url,
      {
        headers: {
          Accept: "application/octet-stream",
          "User-Agent": "BlackForestTools-shell-update",
        },
      },
      (response) => {
        const status = response.statusCode || 0;
        if (status >= 300 && status < 400 && response.headers.location) {
          response.resume();
          resolve(downloadToFile(response.headers.location, destPath, redirects + 1));
          return;
        }
        if (status !== 200) {
          response.resume();
          reject(new Error(`Download answered ${status}`));
          return;
        }
        const out = fs.createWriteStream(destPath);
        response.pipe(out);
        out.on("finish", () => {
          out.close(() => resolve(destPath));
        });
        out.on("error", reject);
      },
    );
    request.on("error", reject);
    request.setTimeout(120_000, () => {
      request.destroy(new Error("Timed out downloading Setup"));
    });
  });
}

/**
 * Download Black.Forest.Tools-Setup.exe and launch it (no browser / GitHub page).
 * Used when git update is unavailable so Windows stays one-click like Linux.
 */
async function downloadAndRunSetup(
  downloadUrl,
  {
    tmpDir = os.tmpdir(),
    download = downloadToFile,
    publicKey,
    isValid,
    spawnDetached = (execPath, args, opts) => {
      const child = spawn(execPath, args, { ...opts, detached: true, stdio: "ignore" });
      child.unref();
      return child;
    },
  } = {},
) {
  if (!downloadUrl || !/^https:\/\//i.test(downloadUrl)) {
    throw new Error("No Setup download URL");
  }
  const dest = path.join(
    tmpDir,
    `Black.Forest.Tools-Setup-${Date.now()}-${Math.random().toString(16).slice(2)}.exe`,
  );
  await downloadSigned(downloadUrl, dest, { download, publicKey, isValid });
  const stat = fs.statSync(dest);
  if (!stat.size || stat.size < 1000) {
    removeDownload(dest);
    throw new Error("Setup download looks empty");
  }
  spawnDetached(dest, [], { windowsHide: false });
  return { ok: true, path: dest };
}

async function checkGitUpdate(root, { remote = "origin", branch = DEFAULT_BRANCH } = {}) {
  await runGitAsync(root, ["fetch", "--quiet", remote, branch]);
  const current = await runGitAsync(root, ["rev-parse", "HEAD"]);
  const upstream = await runGitAsync(root, ["rev-parse", `${remote}/${branch}`]);
  if (current === upstream) {
    return {
      mode: "git",
      available: false,
      current,
      upstream,
    };
  }

  let summary = "";
  try {
    summary = await runGitAsync(root, [
      "log",
      "--oneline",
      "--no-decorate",
      `${current}..${upstream}`,
    ]);
  } catch {
    summary = "";
  }

  return {
    mode: "git",
    available: true,
    current,
    upstream,
    summary,
    shortCurrent: current.slice(0, 7),
    shortUpstream: upstream.slice(0, 7),
  };
}

async function checkReleaseUpdate(currentVersion, { repo = DEFAULT_REPO, preferInstaller = false } = {}) {
  const release = await fetchJson(`https://api.github.com/repos/${repo}/releases/latest`);
  const assets = release.assets || [];
  const setup = pickSetupAsset(assets);
  const portable = assets.find(
    (asset) => /portable/i.test(asset.name || "") && /\.exe$/i.test(asset.name || ""),
  );
  const installer = pickInstallerAsset(assets);
  // Tag names are windows-<run>, which is not a semver. Prefer git Setup.exe
  // (Downloads one-click). Portable is dead — only a last-resort bootstrap.
  const asset =
    setup ||
    (preferInstaller && installer ? installer : null) ||
    portable ||
    installer;
  let remoteVersion =
    versionFromReleaseAssetName(portable?.name) ||
    versionFromReleaseAssetName(installer?.name) ||
    versionFromReleaseAssetName(asset?.name) ||
    parseSemver(release.tag_name || "")?.raw ||
    parseSemver(release.name || "")?.raw ||
    null;

  // Git Setup.exe has no semver in the name; release tags are windows-<run>.
  // Still expose the asset so Update can run Setup instead of a GitHub dead end.
  if (!remoteVersion && asset) {
    remoteVersion = String(release.tag_name || release.name || "latest").trim() || "latest";
  }

  if (!remoteVersion) {
    return {
      mode: "release",
      available: false,
      currentVersion,
      reason: "Could not read a version from the latest GitHub release.",
    };
  }

  const parsedRemote = parseSemver(remoteVersion);
  const parsedCurrent = parseSemver(currentVersion);
  const newer =
    parsedRemote && parsedCurrent
      ? compareSemver(parsedRemote, parsedCurrent) > 0
      : Boolean(asset);
  return {
    mode: "release",
    available: newer,
    currentVersion,
    remoteVersion,
    releaseName: release.name || release.tag_name || remoteVersion,
    releaseUrl: release.html_url,
    downloadUrl: asset?.browser_download_url || release.html_url,
    assetName: asset?.name || null,
    runSetup: Boolean(setup && asset && asset === setup),
  };
}

function captureLaunchSha(root, opts) {
  const gitRoot = resolveGitUpdateRoot(root, opts);
  if (!gitRoot) return null;
  try {
    return readGitTip(gitRoot);
  } catch {
    return null;
  }
}

async function checkShellUpdate({
  root = appRootFromMain(),
  currentVersion,
  packaged = false,
  repo = DEFAULT_REPO,
  branch = DEFAULT_BRANCH,
  deskRoots,
  hasRemote,
  launchedSha = null,
  checkGit = checkGitUpdate,
  checkRelease = checkReleaseUpdate,
} = {}) {
  // Git in-place wins over packaged/Portable: Setup (Windows) and Manjaro clones
  // update via git pull. `packaged` alone must not force a Portable download.
  const resolveOpts = { deskRoots };
  if (typeof hasRemote === "function") resolveOpts.hasRemote = hasRemote;
  const gitRoot = resolveGitUpdateRoot(root, resolveOpts);
  if (gitRoot) {
    try {
      const info = await checkGit(gitRoot, { branch });
      const withRoot = { ...info, root: gitRoot };
      const launched = normalizeSha(launchedSha);
      const current = normalizeSha(info.current);
      const upstream = normalizeSha(info.upstream);
      // The 30-minute task may already have pulled. HEAD then matches GitHub
      // while this process is still the previous copy — say so, don't claim
      // the running window is current.
      if (!withRoot.available && launched && current && launched !== current && current === upstream) {
        return {
          ...withRoot,
          available: true,
          restartOnly: true,
          summary: "The Tools folder already has this update. Restart to load it.",
        };
      }
      // Packaged installer next to a checkout that is already current: the
      // running exe's version can still be older than the published release.
      if (!withRoot.available && packaged && currentVersion) {
        try {
          const release = await checkRelease(currentVersion, { repo, preferInstaller: true });
          if (release && release.available) return { ...release, root: gitRoot };
        } catch {
          // Release feed failed; the git result still stands.
        }
      }
      return withRoot;
    } catch (error) {
      // Fetch failed (bad saved token, git missing, ownership). The published
      // Windows release is still the thing this check is supposed to see.
      if (currentVersion) {
        try {
          const release = await checkRelease(currentVersion, {
            repo,
            preferInstaller: Boolean(packaged),
          });
          if (release && release.remoteVersion) {
            return {
              ...release,
              root: gitRoot,
              gitError: error instanceof Error ? error.message : String(error),
            };
          }
        } catch {
          // Keep the original git failure if the release feed is down too.
        }
      }
      throw error;
    }
  }
  // True portable / AppImage / no shop-desktop remote: offer release download.
  // (Portable asset is the bootstrap fallback; Setup desks should not land here.)
  return checkRelease(currentVersion, { repo, preferInstaller: Boolean(packaged) });
}

/**
 * Windows: hard-stop (taskkill /F /T) every Tools/Electron/Labels holder under
 * the install root except this PID. Cap'n: Update/Setup "in use" when node or
 * orphan Labels still hold shop-desktop\labels or electron.exe.
 */
function stopWindowsUpdateHolders(
  {
    platform = process.platform,
    selfPid = process.pid,
    installRoot = "",
    execFileSyncFn = (...args) => require("node:child_process").execFileSync(...args),
  } = {},
) {
  if (platform !== "win32") return { stopped: [] };
  const root = String(installRoot || "")
    .replace(/'/g, "''")
    .replace(/\\/g, "\\\\");
  const ps = [
    "$ErrorActionPreference = 'SilentlyContinue'",
    `$root = '${root}'`,
    "$self = " + Number(selfPid),
    "$ids = @{}",
    "Get-CimInstance Win32_Process | ForEach-Object {",
    "  $id = $_.ProcessId; if (-not $id -or $id -eq $self) { return }",
    "  $cmd = [string]$_.CommandLine; $exe = [string]$_.ExecutablePath; $name = [string]$_.Name",
    "  $ours = $false",
    "  if ($cmd -match 'labels[\\\\/]+server\\.mjs' -or $cmd -match 'label-connect[\\\\/]+server\\.mjs') { $ours = $true }",
    "  if ($cmd -match 'shop-desktop' -or $cmd -match 'Black Forest') { $ours = $true }",
    "  if ($root -and $cmd -and ($cmd.IndexOf($root, [StringComparison]::OrdinalIgnoreCase) -ge 0)) { $ours = $true }",
    "  if ($exe -and $root -and $exe.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { $ours = $true }",
    "  if ($ours) { $ids[$id] = $true }",
    "}",
    "foreach ($n in @('electron','node')) {",
    "  Get-Process -Name $n -ErrorAction SilentlyContinue | ForEach-Object {",
    "    if ($_.Id -eq $self) { return }",
    "    try {",
    "      $p = [string]$_.Path",
    "      if ($p -and $root -and $p.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { $ids[$_.Id] = $true }",
    "    } catch {}",
    "  }",
    "}",
    "$ids.Keys | ForEach-Object { $_ }",
  ].join("; ");
  let stdout = "";
  try {
    stdout = String(
      execFileSyncFn(
        "powershell.exe",
        ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps],
        { encoding: "utf8", windowsHide: true, timeout: 20_000 },
      ) || "",
    );
  } catch {
    return { stopped: [] };
  }
  const stopped = [];
  for (const line of stdout.split(/\r?\n/)) {
    const pid = Number(String(line || "").trim());
    if (!Number.isInteger(pid) || pid <= 0 || pid === selfPid) continue;
    try {
      execFileSyncFn("taskkill.exe", ["/PID", String(pid), "/T", "/F"], {
        encoding: "utf8",
        windowsHide: true,
        timeout: 8_000,
        stdio: ["ignore", "pipe", "pipe"],
      });
      stopped.push(pid);
    } catch {
      // already gone
    }
  }
  return { stopped };
}

/**
 * Apply a git-checkout update.
 * On Linux and Windows, only pull + flag pending npm — the launcher runs npm
 * after quit so the live Electron binary is not deleted mid-download (Windows:
 * "file in use" / Cap'n "desktop is in use"; Linux: "Could not download the
 * window runtime" on relaunch).
 */
/**
 * Files that decide what npm installs. When an update touches none of them the
 * installed packages are already right and `npm install` is skipped, the same
 * rule the Windows background updater (scripts/update-git-checkout.ps1) uses.
 */
function changesNeedNpmInstall(files) {
  return (files || []).some((raw) => {
    const file = String(raw || "").trim().replace(/\\/g, "/");
    return (
      file === "package.json" ||
      file === "package-lock.json" ||
      /^labels\/package[^/]*\.json$/.test(file) ||
      file.startsWith("scripts/postinstall-")
    );
  });
}

function runNpmInstallAsync(root, { env = cleanUpdateEnv() } = {}) {
  const npm = process.platform === "win32" ? "npm.cmd" : "npm";
  return new Promise((resolve, reject) => {
    execFile(
      npm,
      ["install"],
      {
        cwd: root,
        encoding: "utf8",
        timeout: 600_000,
        maxBuffer: 32 * 1024 * 1024,
        env,
        // Node refuses to spawn .cmd files directly on Windows (EINVAL since 20.12).
        shell: process.platform === "win32",
        windowsHide: true,
      },
      (error, stdout, stderr) => {
        if (error) {
          const detail = String(stderr || stdout || "").trim();
          reject(new Error(detail || "npm install failed after pulling the update"));
          return;
        }
        try {
          assertRuntimeReady(root);
          resolve({ ok: true });
        } catch (failure) {
          reject(failure);
        }
      },
    );
  });
}

/**
 * Pull the update and install packages when it changed them. Async on purpose:
 * a pull plus `npm install` can take minutes, and doing it synchronously on
 * Electron's main thread freezes the window (Windows "Not responding").
 */
/**
 * Land the desk tip on origin/<branch>.
 *
 * Cap’n desks sometimes sit on a leftover feature branch (e.g. labels-http-health
 * at 88b808f while origin/main is 4c1c06c). Plain `git pull --ff-only origin main`
 * while not on main does not switch branches, so Update → restart → same prompt.
 * Fetch + `checkout -B <branch> origin/<branch>` matches Setup / install-linux-desk.
 */
async function landGitTip(
  runGitFn,
  { remote = "origin", branch = DEFAULT_BRANCH } = {},
) {
  await runGitFn(["fetch", "--quiet", remote, branch]);
  const upstream = normalizeSha(await runGitFn(["rev-parse", `${remote}/${branch}`]));
  if (!upstream) {
    throw new Error(`Could not read ${remote}/${branch} after fetch`);
  }
  // -B creates/resets local <branch> to the remote tip and checks it out, even
  // when Tools was left on a feature branch.
  await runGitFn(["checkout", "-B", branch, `${remote}/${branch}`]);
  const after = normalizeSha(await runGitFn(["rev-parse", "HEAD"]));
  if (!after || after !== upstream) {
    throw new Error(
      `Update did not land ${branch} tip (${(after || "unknown").slice(0, 7)} ≠ ${upstream.slice(0, 7)}).`,
    );
  }
  return { beforeUpstream: upstream, after };
}

/**
 * Rewrite Start Menu / Desktop / update-task shortcuts after a Windows git update.
 * Same script as Setup and the 30-minute task (`install-windows.ps1 -NoAutostart`).
 * Keeps TargetPath on wscript.exe so Start search stays indexable after Update and restart.
 * Non-fatal: a shortcut refresh failure must not roll back a landed tip.
 */
function refreshWindowsShortcuts(
  root,
  {
    platform = process.platform,
    spawnSyncFn = spawnSync,
    exists = fs.existsSync,
  } = {},
) {
  if (platform !== "win32") return { ran: false, reason: "not-windows" };
  const script = path.join(root, "scripts", "install-windows.ps1");
  if (!exists(script)) return { ran: false, reason: "missing-script" };
  const result = spawnSyncFn(
    "powershell.exe",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script, "-NoAutostart"],
    {
      cwd: root,
      windowsHide: true,
      encoding: "utf8",
      timeout: 180_000,
    },
  );
  const code = result && typeof result.status === "number" ? result.status : 1;
  if (code !== 0) {
    return {
      ran: true,
      ok: false,
      code,
      stderr: String((result && result.stderr) || "").slice(0, 500),
    };
  }
  return { ran: true, ok: true };
}

async function applyGitUpdate(
  root,
  {
    remote = "origin",
    branch = DEFAULT_BRANCH,
    platform = process.platform,
    runGitFn = (args) => runGitAsync(root, args, { timeoutMs: 120_000 }),
    runNpmFn = () => runNpmInstallAsync(root),
    packagesReadyFn = () => fs.existsSync(path.join(root, "node_modules", "electron")),
    refreshShortcutsFn = null,
    stopHoldersFn = null,
    onStep = () => {},
  } = {},
) {
  onStep("download");
  if (platform === "win32") {
    const stop =
      typeof stopHoldersFn === "function"
        ? stopHoldersFn
        : () => stopWindowsUpdateHolders({ platform, installRoot: root });
    try {
      await Promise.resolve(stop());
    } catch {
      // best-effort — git may still fail with a clear "in use" reason
    }
  }
  let before = "";
  try {
    before = normalizeSha(await runGitFn(["rev-parse", "HEAD"]));
  } catch {
    before = "";
  }
  await landGitTip(runGitFn, { remote, branch });
  ensureLauncherScriptsExecutable(root);

  let needsNpm = true;
  if (before) {
    try {
      const changed = await runGitFn(["diff", "--name-only", before, "HEAD"]);
      needsNpm = changesNeedNpmInstall(String(changed || "").split("\n"));
    } catch {
      needsNpm = true;
    }
  }
  if (!needsNpm && !packagesReadyFn()) needsNpm = true;

  let npmInstalled = false;
  let deferredNpm = false;

  if (needsNpm) {
    if (platform === "linux" || platform === "win32") {
      // Launcher (bash / launch-tools.vbs) installs after Electron has quit so
      // electron.exe is never overwritten while Tools/widget still hold it.
      markPendingNpmInstall(root);
      deferredNpm = true;
    } else {
      onStep("install");
      await runNpmFn();
      npmInstalled = true;
    }
  }

  // Windows: always refresh shortcuts after a successful tip land so Check for
  // updates → Update and restart rewrites Start Menu the same way Setup / the
  // 30-minute task do (wscript.exe TargetPath, not a bare .vbs).
  if (platform === "win32") {
    onStep("shortcuts");
    const refresh =
      typeof refreshShortcutsFn === "function"
        ? refreshShortcutsFn
        : () => refreshWindowsShortcuts(root, { platform });
    try {
      await Promise.resolve(refresh());
    } catch {
      // Non-fatal — tip already landed; Cap'n can still run Setup / install-windows.ps1.
    }
  }

  return {
    mode: "git",
    applied: true,
    deferredNpm,
    npmInstalled,
  };
}

/** Linux: relaunch argv so ensure-electron / pending npm run before Electron starts. */
function linuxRelaunchSpec(root) {
  const launcher = path.join(root, "scripts", "blackforest-tools.sh");
  if (!fs.existsSync(launcher)) return null;
  return {
    execPath: "/bin/bash",
    args: [launcher],
  };
}

/**
 * Windows: always relaunch through launch-tools.vbs / launch-widget.vbs.
 * Bare `electron.exe` or `app.relaunch()` with argv `.` and a wrong cwd opens
 * Electron's default welcome page instead of the shop — Cap'n ship-blocker.
 */
function windowsRelaunchSpec(
  root,
  {
    widget = false,
    systemRoot = process.env.SystemRoot || process.env.WINDIR || "C:\\Windows",
    exists = fs.existsSync,
  } = {},
) {
  const vbs = path.join(root, "scripts", widget ? "launch-widget.vbs" : "launch-tools.vbs");
  if (!exists(vbs)) return null;
  const wscript = path.win32.join(systemRoot, "System32", "wscript.exe");
  return {
    execPath: exists(wscript) ? wscript : "wscript.exe",
    args: ["//nologo", vbs],
    cwd: root,
  };
}

/** Windows/macOS unpackaged: electron binary inside the git checkout. */
function checkoutElectronPath(root, platform = process.platform) {
  const dist = path.join(root, "node_modules", "electron", "dist");
  return platform === "win32"
    ? path.join(dist, "electron.exe")
    : path.join(dist, "electron");
}

/**
 * Relaunch Tools after a git update.
 * Linux always goes through blackforest-tools.sh (pending npm + ensure-electron).
 * Windows always goes through launch-tools.vbs so cwd + app path stay correct
 * (never Electron's default welcome page).
 * If the update root differs from the running app (Portable → Setup checkout),
 * spawn that checkout's launcher / Electron instead of relaunching Portable.
 *
 * @returns {"linux-launcher"|"windows-launcher"|"checkout-electron"|"app-relaunch"}
 */
function relaunchAfterGitUpdate(
  gitRoot,
  {
    runningRoot = appRootFromMain(),
    packaged = false,
    platform = process.platform,
    widget = false,
    relaunchApp = null,
    spawnDetached = (execPath, args, opts) => {
      const child = spawn(execPath, args, { ...opts, detached: true, stdio: "ignore" });
      child.unref();
      return child;
    },
    exists = fs.existsSync,
  } = {},
) {
  if (platform === "linux") {
    const spec = linuxRelaunchSpec(gitRoot);
    if (spec && typeof relaunchApp === "function") {
      relaunchApp({ execPath: spec.execPath, args: spec.args });
      return "linux-launcher";
    }
  }

  if (platform === "win32") {
    const spec = windowsRelaunchSpec(gitRoot, { widget, exists });
    if (spec) {
      spawnDetached(spec.execPath, spec.args, {
        cwd: spec.cwd,
        windowsHide: true,
      });
      return "windows-launcher";
    }
  }

  const sameRoot =
    path.resolve(gitRoot || "") === path.resolve(runningRoot || "") && !packaged;
  if (!sameRoot) {
    const electronBin = checkoutElectronPath(gitRoot, platform);
    if (exists(electronBin)) {
      // Absolute checkout path — never rely on cwd + "." (welcome-page trap).
      spawnDetached(electronBin, [gitRoot], { cwd: gitRoot, windowsHide: true });
      return "checkout-electron";
    }
  }

  if (typeof relaunchApp === "function") {
    relaunchApp();
  }
  return "app-relaunch";
}

module.exports = {
  DEFAULT_REPO,
  DEFAULT_BRANCH,
  PENDING_NPM_FLAG,
  appRootFromMain,
  isGitInstall,
  defaultDeskCheckoutRoots,
  isShopDesktopRemoteUrl,
  hasShopDesktopRemote,
  resolveGitUpdateRoot,
  parseSemver,
  compareSemver,
  versionFromReleaseAssetName,
  pickSetupAsset,
  pickPortableAsset,
  pickInstallerAsset,
  gitConfigArgs,
  resolveGitBin,
  normalizeSha,
  captureLaunchSha,
  cleanUpdateEnv,
  ensureElectronBinary,
  runNpmInstall,
  markPendingNpmInstall,
  clearPendingNpmInstall,
  hasPendingNpmInstall,
  finishPendingNpmInstall,
  pendingNpmFlagPath,
  checkGitUpdate,
  checkReleaseUpdate,
  checkShellUpdate,
  landGitTip,
  applyGitUpdate,
  stopWindowsUpdateHolders,
  refreshWindowsShortcuts,
  changesNeedNpmInstall,
  linuxRelaunchSpec,
  windowsRelaunchSpec,
  checkoutElectronPath,
  relaunchAfterGitUpdate,
  downloadAndRunSetup,
};
