"use strict";

const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const PREFIX = "blackforest-sign-in-";
/** Longer than a browser needs to start. The link in the page works once anyway. */
const PAGE_LIFE_MS = 60_000;

function escapeHtml(text) {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

/**
 * On Linux every account can read a command line, so the browser gets the path of a
 * small page that only this user can read, and the page holds the one-time link.
 * Downloads first: browsers installed as Snap or Flatpak can read it, but not hidden folders.
 */
function writeSignInPage(url, { dirs = [path.join(os.homedir(), "Downloads"), os.homedir()] } = {}) {
  const href = escapeHtml(new URL(url).href);
  const html = `<!doctype html>
<meta charset="utf-8">
<meta name="referrer" content="no-referrer">
<meta http-equiv="refresh" content="0;url=${href}">
<title>Black Forest Shop</title>
<p><a href="${href}">Open the shop</a></p>
`;
  let lastError = null;
  for (const dir of dirs) {
    try {
      removeOldPages(dir);
      const file = path.join(dir, `${PREFIX}${crypto.randomBytes(8).toString("hex")}.html`);
      fs.writeFileSync(file, html, { flag: "wx", mode: 0o600 });
      return file;
    } catch (error) {
      lastError = error;
    }
  }
  throw lastError;
}

/** Pages left behind when Tools closed before it could delete them. */
function removeOldPages(dir, nowMs = Date.now()) {
  for (const name of fs.readdirSync(dir)) {
    if (!name.startsWith(PREFIX) || !name.endsWith(".html")) continue;
    const file = path.join(dir, name);
    try {
      if (nowMs - fs.statSync(file).mtimeMs > PAGE_LIFE_MS) fs.unlinkSync(file);
    } catch {
      // Gone already.
    }
  }
}

module.exports = { PAGE_LIFE_MS, writeSignInPage };

// `node sign-in-page.js [folder]`: the link on stdin, the path of the page on stdout.
if (require.main === module) {
  const dir = process.argv[2];
  const options = dir ? { dirs: [dir, os.homedir()] } : {};
  process.stdout.write(writeSignInPage(fs.readFileSync(0, "utf8").trim(), options));
}
