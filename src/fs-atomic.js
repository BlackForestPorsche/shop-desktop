"use strict";

const fs = require("node:fs");

const RETRYABLE = new Set(["EPERM", "EBUSY", "EACCES"]);

function sleepSync(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

/** Run a file change again for a moment when Windows says another program has the file open. */
function withRetry(change, { attempts = 8, delayMs = 25, sleep = sleepSync } = {}) {
  let lastError = null;
  for (let i = 0; i < attempts; i += 1) {
    try {
      change();
      return;
    } catch (error) {
      lastError = error;
      if (!error || !RETRYABLE.has(error.code)) {
        throw error;
      }
      sleep(delayMs * (i + 1));
    }
  }
  throw lastError;
}

/**
 * Windows refuses to rename over a file another process holds open (a widget or
 * Desk reading widget-session.json at that instant). Retry briefly; other
 * platforms behave like plain renameSync.
 */
function renameWithRetry(from, to, { rename = fs.renameSync, ...retry } = {}) {
  withRetry(() => rename(from, to), retry);
}

/** Delete a file with the same short retry. A file that is not there is fine. */
function unlinkWithRetry(file, { unlink = fs.unlinkSync, ...retry } = {}) {
  withRetry(() => {
    try {
      unlink(file);
    } catch (error) {
      if (!error || error.code !== "ENOENT") {
        throw error;
      }
    }
  }, retry);
}

module.exports = { renameWithRetry, unlinkWithRetry };
