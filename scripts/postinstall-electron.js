"use strict";

const path = require("node:path");
const { ensureElectronBinary, ensureLauncherScriptsExecutable } = require("./electron-binary");
const { brandElectronIcon } = require("./brand-electron-icon");

const root = path.join(__dirname, "..");
ensureLauncherScriptsExecutable(root);
const result = ensureElectronBinary(root, { log: (line) => console.log(line) });

// npm is still installing electron; its own install script runs next.
if (result.state === "missing-package") process.exit(0);

if (result.ok) {
  const brand = brandElectronIcon(root);
  if (brand.ok && !brand.skipped) {
    console.log("brand-electron-icon: stamped assets/icon.ico into electron.exe");
  } else if (!brand.ok && !brand.skipped) {
    console.log(`brand-electron-icon: ${brand.error || brand.reason}`);
  }
}

process.exit(result.ok ? 0 : 1);
