"use strict";

/**
 * Stamp assets/icon.ico into node_modules/electron/dist/electron.exe so the
 * Windows taskbar / Alt-Tab show Black Forest Tools instead of the stock
 * Electron atom. No-op on non-Windows or when the PE / ico is missing.
 *
 * Pure-JS PE edit via `resedit` (works when this script runs on the desk).
 */

const fs = require("node:fs");
const path = require("node:path");

function brandElectronIcon(
  root = path.join(__dirname, ".."),
  {
    platform = process.platform,
    exists = fs.existsSync,
    readFile = fs.readFileSync,
    writeFile = fs.writeFileSync,
    loadResedit = () => require("resedit"),
  } = {},
) {
  if (platform !== "win32") {
    return { ok: true, skipped: true, reason: "not-win32" };
  }

  const exe = path.join(root, "node_modules", "electron", "dist", "electron.exe");
  const ico = path.join(root, "assets", "icon.ico");
  if (!exists(exe)) return { ok: false, skipped: true, reason: "missing-electron" };
  if (!exists(ico)) return { ok: false, skipped: true, reason: "missing-ico" };

  let ResEdit;
  try {
    ResEdit = loadResedit();
  } catch (error) {
    return {
      ok: false,
      skipped: true,
      reason: "missing-resedit",
      error: error instanceof Error ? error.message : String(error),
    };
  }

  try {
    const exeBuf = Buffer.from(readFile(exe));
    const icoBuf = Buffer.from(readFile(ico));
    if (exeBuf.length < 2 || exeBuf[0] !== 0x4d || exeBuf[1] !== 0x5a) {
      return { ok: false, skipped: true, reason: "not-pe" };
    }

    const NtExecutable = ResEdit.NtExecutable || ResEdit.default?.NtExecutable;
    const NtExecutableResource = ResEdit.NtExecutableResource || ResEdit.default?.NtExecutableResource;
    const Data = ResEdit.Data || ResEdit.default?.Data;
    const IconGroupEntry =
      ResEdit.Resource?.IconGroupEntry || ResEdit.default?.Resource?.IconGroupEntry;
    if (!NtExecutable || !NtExecutableResource || !Data?.IconFile || !IconGroupEntry?.replaceIconsForResource) {
      return { ok: false, skipped: true, reason: "resedit-api" };
    }

    const exeFile = NtExecutable.from(exeBuf, { ignoreCertErrors: true });
    const res = NtExecutableResource.from(exeFile);
    const iconFile = Data.IconFile.from(icoBuf);
    // Electron's main icon group is typically id 1 (en-US 1033).
    IconGroupEntry.replaceIconsForResource(
      res.entries,
      1,
      1033,
      iconFile.icons.map((icon) => icon.data),
    );
    res.outputResource(exeFile);
    const out = Buffer.from(exeFile.generate());
    writeFile(exe, out);
    return { ok: true, skipped: false, bytes: out.length, exe, ico };
  } catch (error) {
    return {
      ok: false,
      skipped: false,
      reason: "brand-failed",
      error: error instanceof Error ? error.message : String(error),
    };
  }
}

if (require.main === module) {
  const result = brandElectronIcon();
  if (result.skipped) {
    console.log(`brand-electron-icon: skipped (${result.reason})`);
    process.exit(0);
  }
  if (!result.ok) {
    console.error(`brand-electron-icon: ${result.error || result.reason}`);
    process.exit(0); // never fail install over icon branding
  }
  console.log(`brand-electron-icon: branded ${result.exe}`);
}

module.exports = { brandElectronIcon };
