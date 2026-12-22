#!/usr/bin/env node
"use strict";

/**
 * Native messaging host for Black Forest Desk.
 * Desk asks for the machine-local bridge secret and then sends it on bridge
 * calls. Never writes the secret to stdout except inside the framed reply.
 * Never logs the secret.
 */

const { ensureBridgeSecret } = require("./desk-bridge-auth");

const HOST_NAME = "com.blackforestautomotive.desk_bridge";

function readNativeMessage(stdin = process.stdin) {
  return new Promise((resolve, reject) => {
    const header = Buffer.alloc(4);
    let headerGot = 0;
    const onReadable = () => {
      try {
        while (headerGot < 4) {
          const chunk = stdin.read(4 - headerGot);
          if (!chunk) return;
          chunk.copy(header, headerGot);
          headerGot += chunk.length;
        }
        const length = header.readUInt32LE(0);
        if (length <= 0 || length > 1024 * 1024) {
          cleanup();
          reject(new Error("bad_native_length"));
          return;
        }
        const body = stdin.read(length);
        if (!body) return;
        cleanup();
        resolve(JSON.parse(body.toString("utf8")));
      } catch (error) {
        cleanup();
        reject(error);
      }
    };
    const onEnd = () => {
      cleanup();
      resolve(null);
    };
    const onError = (error) => {
      cleanup();
      reject(error);
    };
    function cleanup() {
      stdin.off("readable", onReadable);
      stdin.off("end", onEnd);
      stdin.off("error", onError);
    }
    stdin.on("readable", onReadable);
    stdin.on("end", onEnd);
    stdin.on("error", onError);
    onReadable();
  });
}

function writeNativeMessage(message, stdout = process.stdout) {
  const body = Buffer.from(JSON.stringify(message), "utf8");
  const header = Buffer.alloc(4);
  header.writeUInt32LE(body.length, 0);
  stdout.write(header);
  stdout.write(body);
}

function replyFor(message, env = process.env, platform = process.platform) {
  const type = message && typeof message === "object" ? String(message.type || "") : "";
  if (type !== "getBridgeSecret") {
    return { ok: false, error: "unknown_type" };
  }
  const secret = ensureBridgeSecret(env, platform);
  if (!secret || secret.length < 32) {
    return { ok: false, error: "bridge_secret_unavailable" };
  }
  return { ok: true, secret };
}

async function main() {
  const message = await readNativeMessage();
  if (!message) {
    return;
  }
  writeNativeMessage(replyFor(message));
}

if (require.main === module) {
  main().catch(() => {
    process.exitCode = 1;
  });
}

module.exports = {
  HOST_NAME,
  readNativeMessage,
  writeNativeMessage,
  replyFor,
};
