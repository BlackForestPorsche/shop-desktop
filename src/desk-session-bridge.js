"use strict";

/**
 * Loopback HTTP bridge so Black Forest Desk (Firefox/Chromium extension) can
 * share the widget Bearer with Tools / Plasma without re-typing the desk PIN.
 *
 * Binds 127.0.0.1 only. Never logs the token or the bridge secret.
 *
 * GET    /v1/widget-session  — Desk imports Tools/Plasma session.
 *                             Every caller needs X-Blackforest-Bridge-Secret.
 * POST   /v1/widget-session  — Desk (or site capture) publishes token into the shared file.
 *                             Same secret as GET.
 * DELETE /v1/widget-session  — website/Desk lock → clear shared Bearer (+ Tools SPA via onLock).
 *                             Same secret as GET.
 * POST   /v1/lock            — same as DELETE (explicit lock alias). Same auth.
 * POST   /v1/follow          — AllData RO scrape → open /job in Tools when Follow is on.
 *                             Same secret as GET.
 * GET    /v1/hello           — Tools proves that it knows the secret (bridge-proof.js). Desk
 *                             then signs its requests instead of sending the secret.
 */

const http = require("node:http");
const {
  readSession,
  writeSession,
  peekSession,
  sessionIsExpired,
  purgeExpiredSession,
  clearSession,
} = require("./shared-session");
const { sessionId } = require("./lock-latch");
const {
  ensureBridgeSecret,
  deskExtensionOrigins,
  createDeskOriginCache,
  isLoopbackHostHeader,
  bridgeCallerAuthorized,
  bridgeCorsHeaders,
  SECRET_HEADER,
} = require("./desk-bridge-auth");
const {
  PATH_HELLO,
  AUTH_HEADER,
  PROOF_HEADER,
  proofRequired,
  socketAddress,
  createBridgeProof,
} = require("./bridge-proof");

const DEFAULT_HOST = "127.0.0.1";
const DEFAULT_PORT = 8788;
const PATH_HEALTH = "/health";
const PATH_SESSION = "/v1/widget-session";
const PATH_LOCK = "/v1/lock";
const PATH_FOLLOW = "/v1/follow";
const HEALTH_REMINT_MS = 4_000;

function bridgePort(env = process.env) {
  const raw = env.BLACKFOREST_DESK_BRIDGE_PORT || env.BF_DESK_BRIDGE_PORT;
  const n = raw ? Number.parseInt(String(raw), 10) : DEFAULT_PORT;
  return Number.isFinite(n) && n > 0 && n < 65536 ? n : DEFAULT_PORT;
}

function bridgeHost(env = process.env) {
  const host = String(env.BLACKFOREST_DESK_BRIDGE_HOST || DEFAULT_HOST).trim();
  // Refuse non-loopback binds — this endpoint returns a Bearer token.
  if (host !== "127.0.0.1" && host !== "localhost" && host !== "::1") {
    return DEFAULT_HOST;
  }
  return host === "localhost" ? "127.0.0.1" : host;
}

function json(req, res, status, body, deskOrigins) {
  const payload = JSON.stringify(body);
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Content-Length": Buffer.byteLength(payload),
    ...(req.signReply ? { [PROOF_HEADER]: req.signReply(status, payload) } : {}),
    ...bridgeCorsHeaders(req, deskOrigins),
  });
  res.end(payload);
}

function sessionPayload(session) {
  if (!session || !session.token) {
    return null;
  }
  return {
    ok: true,
    token: session.token,
    expiresAt: session.expiresAt,
    person: session.person || "",
    role: session.role || "",
    source: "blackforest-tools",
  };
}

function missMeta(peek) {
  const stale = typeof peek === "function" ? peek() : peekSession();
  const expired = sessionIsExpired(stale);
  return {
    sessionExpired: expired,
    person: stale && stale.person ? stale.person : "",
    hint: expired ? "bridge_up_session_expired" : "bridge_up_no_session",
    message: expired
      ? "Tools session expired — unlock Tools again (or Use shop session / desk PIN in Desk)."
      : "Tools is running, but has no shared Bearer yet. Re-unlock Tools with your desk PIN, or unlock the shop site in this Firefox profile.",
  };
}

function readBody(req) {
  if (typeof req.checkedBody === "string") {
    return Promise.resolve(req.checkedBody);
  }
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    req.on("data", (chunk) => {
      size += chunk.length;
      if (size > 32_768) {
        reject(new Error("body_too_large"));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on("end", () => {
      resolve(Buffer.concat(chunks).toString("utf8"));
    });
    req.on("error", reject);
  });
}

function parsePublishBody(text) {
  let data;
  try {
    data = JSON.parse(text || "{}");
  } catch {
    return null;
  }
  if (!data || typeof data !== "object") {
    return null;
  }
  const token = data.token || data.widgetToken || data.accessToken || data.bearer;
  const expiresAt = data.expiresAt || data.widgetExpiresAt;
  if (!token || !expiresAt) {
    return null;
  }
  return {
    token: String(token),
    expiresAt: String(expiresAt),
    person: data.person ? String(data.person).trim().toLowerCase() : "",
    role: data.role ? String(data.role) : "",
    loginAt: new Date().toISOString(),
  };
}

/**
 * @param {{
 *   readSession?: typeof readSession,
 *   writeSession?: typeof writeSession,
 *   peekSession?: typeof peekSession,
 *   host?: string,
 *   port?: number,
 *   onPublished?: (session: object) => void,
 *   onSessionMiss?: (info: { sessionExpired: boolean }) => void | Promise<void>,
 *   onLock?: (info: { source: string }) => void | Promise<void>,
 *   clearSession?: typeof clearSession,
 *   acceptPublish?: (session: object) => boolean,
 *   lockInfo?: () => { locked: boolean, lockedAt: number },
 *   bridgeSecret?: string,
 *   requireProof?: boolean,
 *   deskExtensionOrigins?: Iterable<string>,
 *   env?: NodeJS.ProcessEnv,
 * }} [opts]
 */
function startDeskSessionBridge(opts = {}) {
  const read = opts.readSession || readSession;
  const write = opts.writeSession || writeSession;
  const peek = opts.peekSession || peekSession;
  const clear = opts.clearSession || clearSession;
  const host = opts.host || bridgeHost();
  const port = opts.port != null ? opts.port : bridgePort();
  const env = opts.env || process.env;
  const bridgeSecret =
    typeof opts.bridgeSecret === "string" && opts.bridgeSecret
      ? opts.bridgeSecret
      : ensureBridgeSecret(env);
  const proof = createBridgeProof(bridgeSecret);
  const strict = opts.requireProof != null ? opts.requireProof : proofRequired(env);
  const fixedDeskOrigins = opts.deskExtensionOrigins
    ? new Set(opts.deskExtensionOrigins)
    : null;

  const cachedDeskOrigins = createDeskOriginCache({ read: () => deskExtensionOrigins(env) });

  function currentDeskOrigins(req) {
    return fixedDeskOrigins || cachedDeskOrigins(req.headers.origin);
  }

  function isLocked() {
    return typeof opts.lockInfo === "function" && Boolean(opts.lockInfo().locked);
  }

  /** The session Desk may see: none while locked, unless it is a newer unlock. */
  function readShared() {
    const session = read();
    if (!session || !isLocked()) {
      return session;
    }
    return typeof opts.acceptPublish === "function" && opts.acceptPublish(session) ? session : null;
  }

  async function applyLock(source) {
    const existing = read();
    const had = Boolean(existing && existing.token);
    // Prefer onLock (Tools clears jar + revokes Bearer). Fallback: drop shared file only.
    try {
      if (typeof opts.onLock === "function") {
        await opts.onLock({ source: source || "bridge", session: existing || null });
      } else {
        clear();
      }
    } catch (error) {
      // Still drop the shared file, but do not tell Desk that the lock worked.
      try {
        clear();
      } catch {
        // The error below already reports it.
      }
      throw error;
    }
    return {
      ok: true,
      locked: true,
      hadSession: had,
      source: source || "bridge",
    };
  }

  const servers = [];

  function createServer() {
    const server = http.createServer((req, res) => {
      // Any synchronous throw here would be an uncaught exception in Tools' main process.
      try {
        if (req.headers[AUTH_HEADER] && isLoopbackHostHeader(req.headers.host)) {
          handleSignedRequest(req, res);
          return;
        }
        if (strict) {
          delete req.headers[SECRET_HEADER];
          delete req.headers.authorization;
        }
        handleRequest(req, res);
      } catch (error) {
        try {
          if (!res.headersSent) {
            json(req, res, 500, { ok: false, error: "bridge_error" }, currentDeskOrigins(req));
          } else {
            res.end();
          }
        } catch {
          // socket already gone
        }
      }
    });
    server.on("clientError", (_error, socket) => {
      try {
        socket.destroy();
      } catch {
        // ignore
      }
    });
    servers.push(server);
    return server;
  }

  const server = createServer();
  // Linux resolves "localhost" to ::1 first. A v4-only bind looks like Tools
  // is signed out to Firefox/Chromium even though 127.0.0.1 would answer.
  const alsoV6 = host === "127.0.0.1" && opts.ipv6 !== false;
  let v6 = null;
  if (alsoV6) {
    v6 = createServer();
    v6.on("error", () => {
      // No IPv6, or ::1 already taken. 127.0.0.1 still serves the bridge.
    });
  }

  function handleSignedRequest(req, res) {
    readBody(req)
      .then((body) => {
        const address = socketAddress(req.socket);
        const nonce = proof.accept({
          header: req.headers[AUTH_HEADER],
          address,
          method: req.method || "GET",
          target: req.url || "/",
          body,
        });
        if (!nonce) {
          json(req, res, 401, { ok: false, error: "unauthorized" }, currentDeskOrigins(req));
          return;
        }
        req.checkedBody = body;
        // As good as the secret itself for the checks below.
        req.headers[SECRET_HEADER] = bridgeSecret;
        req.signReply = (status, payload) => proof.reply({ address, nonce, status, body: payload });
        handleRequest(req, res);
      })
      .catch(() => {
        if (!res.headersSent && !res.destroyed) {
          json(req, res, 400, { ok: false, error: "bad_request" }, currentDeskOrigins(req));
        }
      });
  }

  function handleRequest(req, res) {
    const method = req.method || "GET";
    if (!isLoopbackHostHeader(req.headers.host)) {
      json(req, res, 403, { ok: false, error: "forbidden_host" }, new Set());
      return;
    }
    const deskOrigins = currentDeskOrigins(req);
    const reply = (status, body) => json(req, res, status, body, deskOrigins);
    if (method === "OPTIONS") {
      reply(204, {});
      return;
    }

    let pathname = "/";
    let query;
    try {
      const url = new URL(req.url || "/", `http://${host}:${port}`);
      pathname = url.pathname;
      query = url.searchParams;
    } catch {
      reply(400, { ok: false, error: "bad_request" });
      return;
    }

    if (pathname === PATH_HELLO) {
      if (method !== "GET") {
        reply(405, { ok: false, error: "method_not_allowed" });
        return;
      }
      const answer = proof.hello(socketAddress(req.socket), query.get("nonce"));
      reply(answer ? 200 : 400, answer || { ok: false, error: "bad_request" });
      return;
    }

    if (pathname === PATH_HEALTH || pathname === "/") {
      if (method !== "GET") {
        reply(405, { ok: false, error: "method_not_allowed" });
        return;
      }
      // Any program on this computer can ask. Only Desk learns who is signed in.
      const hidden = strict && !bridgeCallerAuthorized(req, bridgeSecret, deskOrigins).ok;
      const respondHealth = (session) => {
        const meta = session && session.token
          ? {
              hasSession: true,
              sessionExpired: false,
              person: session.person || "",
              hint: "session_ready",
            }
          : {
              hasSession: false,
              ...missMeta(peek),
            };
        if (hidden) {
          reply(200, {
            ok: true,
            service: "blackforest-tools-desk-bridge",
            hasSession: meta.hasSession,
          });
          return;
        }
        reply(200, {
          ok: true,
          service: "blackforest-tools-desk-bridge",
          hasSession: meta.hasSession,
          sessionExpired: Boolean(meta.sessionExpired),
          person: meta.person || "",
          hint: meta.hint,
          sessionId: session && session.token ? sessionId(session) : "",
          ...(typeof opts.lockInfo === "function" ? opts.lockInfo() : {}),
        });
      };
      const session = readShared();
      if (session && session.token) {
        respondHealth(session);
        return;
      }
      // An expired Bearer must not read as "Tools signed out" to Desk (which would
      // clear the site gate). Give Tools one chance to re-mint from the live gate first.
      const stale = missMeta(peek);
      if (!hidden && !isLocked() && stale.sessionExpired && typeof opts.onSessionMiss === "function") {
        const bounded = Promise.race([
          Promise.resolve(opts.onSessionMiss({ sessionExpired: true })),
          new Promise((resolve) => setTimeout(resolve, HEALTH_REMINT_MS)),
        ]);
        bounded.then(
          () => respondHealth(readShared()),
          () => respondHealth(readShared()),
        );
        return;
      }
      respondHealth(session);
      return;
    }

    function rejectUnauthorized() {
      const auth = bridgeCallerAuthorized(req, bridgeSecret, deskOrigins);
      if (auth.ok) {
        return false;
      }
      reply(auth.status, { ok: false, error: auth.error });
      return true;
    }

    if (pathname === PATH_LOCK) {
      if (method !== "POST" && method !== "DELETE") {
        reply(405, { ok: false, error: "method_not_allowed" });
        return;
      }
      if (rejectUnauthorized()) {
        return;
      }
      applyLock("v1-lock")
        .then((body) => reply(200, body))
        .catch((error) => {
          reply(500, {
            ok: false,
            error: "lock_failed",
            message: error instanceof Error ? error.message : "lock failed",
          });
        });
      return;
    }

    if (pathname === PATH_FOLLOW) {
      if (method !== "POST") {
        reply(405, { ok: false, error: "method_not_allowed" });
        return;
      }
      if (rejectUnauthorized()) {
        return;
      }
      readBody(req)
        .then((text) => {
          if (typeof opts.onFollow !== "function") {
            reply(200, { ok: true, followed: false, reason: "no_handler" });
            return;
          }
          return Promise.resolve(opts.onFollow(text)).then((result) => {
            const body =
              result && typeof result === "object"
                ? result
                : { ok: true, followed: Boolean(result) };
            reply(body.ok === false && body.error === "missing_ro" ? 400 : 200, {
              ok: body.ok !== false,
              followed: Boolean(body.followed),
              reason: body.reason || (body.followed ? "open_job" : "follow_off"),
              ...(body.error ? { error: body.error } : {}),
              ...(body.href ? { href: body.href } : {}),
            });
          });
        })
        .catch((error) => {
          if (error && error.message === "body_too_large") {
            reply(413, { ok: false, error: "body_too_large", followed: false });
            return;
          }
          reply(200, {
            ok: true,
            followed: false,
            reason: "follow_error",
          });
        });
      return;
    }

    if (pathname === PATH_SESSION) {
      if (method === "GET") {
        if (rejectUnauthorized()) {
          return;
        }
        const respondMiss = () => {
          const meta = missMeta(peek);
          // Drop stale file so health matches Desk (optional purge).
          if (meta.sessionExpired) {
            try {
              purgeExpiredSession();
            } catch {
              // ignore
            }
          }
          reply(404, {
            ok: false,
            error: "no_session",
            hint: meta.hint,
            sessionExpired: Boolean(meta.sessionExpired),
            message: meta.message,
          });
        };

        const payload = sessionPayload(readShared());
        if (payload) {
          reply(200, payload);
          return;
        }

        if (isLocked()) {
          reply(404, {
            ok: false,
            error: "no_session",
            hint: "bridge_up_locked",
            locked: true,
            sessionExpired: false,
            message: "Tools is locked. Unlock with the PIN first.",
          });
          return;
        }

        const meta = missMeta(peek);
        if (typeof opts.onSessionMiss === "function") {
          Promise.resolve(opts.onSessionMiss({ sessionExpired: Boolean(meta.sessionExpired) }))
            .then(() => {
              const retry = sessionPayload(readShared());
              if (retry) {
                reply(200, retry);
                return;
              }
              respondMiss();
            })
            .catch(() => {
              respondMiss();
            });
          return;
        }

        respondMiss();
        return;
      }

      if (method === "POST") {
        if (rejectUnauthorized()) {
          return;
        }
        readBody(req)
          .then((text) => {
            const next = parsePublishBody(text);
            if (!next) {
              reply(400, {
                ok: false,
                error: "bad_request",
                message: "Body needs token + expiresAt (or widgetToken + widgetExpiresAt).",
              });
              return;
            }
            if (typeof opts.acceptPublish === "function" && !opts.acceptPublish(next)) {
              reply(409, {
                ok: false,
                error: "locked",
                message: "Tools is locked. Unlock with the PIN first.",
              });
              return;
            }
            try {
              write(next);
              if (typeof opts.onPublished === "function") {
                opts.onPublished(next);
              }
              reply(200, {
                ok: true,
                person: next.person,
                role: next.role,
                expiresAt: next.expiresAt,
              });
            } catch (error) {
              reply(500, {
                ok: false,
                error: "write_failed",
                message: error instanceof Error ? error.message : "write failed",
              });
            }
          })
          .catch(() => {
            reply(400, { ok: false, error: "bad_request" });
          });
        return;
      }

      if (method === "DELETE") {
        if (rejectUnauthorized()) {
          return;
        }
        applyLock("delete-session")
          .then((body) => reply(200, body))
          .catch((error) => {
            reply(500, {
              ok: false,
              error: "lock_failed",
              message: error instanceof Error ? error.message : "lock failed",
            });
          });
        return;
      }

      reply(405, { ok: false, error: "method_not_allowed" });
      return;
    }

    reply(404, { ok: false, error: "not_found" });
  }

  const ready = new Promise((resolve) => {
    const finish = () => resolve();
    server.once("listening", () => {
      if (!v6) {
        finish();
        return;
      }
      const bound = server.address();
      const boundPort = bound && bound.port ? bound.port : port;
      v6.once("listening", finish);
      v6.once("error", finish);
      try {
        v6.listen(boundPort, "::1");
      } catch {
        finish();
      }
    });
    server.once("error", finish);
  });

  server.listen(port, host);

  return {
    server,
    host,
    port,
    ready,
    close() {
      return Promise.all(
        servers.map(
          (item) =>
            new Promise((resolve) => {
              try {
                item.close(() => resolve());
              } catch {
                resolve();
              }
            }),
        ),
      );
    },
  };
}

module.exports = {
  DEFAULT_HOST,
  DEFAULT_PORT,
  PATH_HEALTH,
  PATH_SESSION,
  PATH_LOCK,
  PATH_FOLLOW,
  bridgeHost,
  bridgePort,
  startDeskSessionBridge,
  sessionPayload,
  parsePublishBody,
  missMeta,
  SECRET_HEADER,
};
