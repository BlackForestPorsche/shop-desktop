import { isDeskExtensionOrigin } from "./desk-origins.mjs";

/** Production shop origins allowed to call the desk Labels HTTP API from the browser. */
export const SHOP_ORIGINS = new Set([
  "https://shop.blackforestautomotive.com",
  "https://www.shop.blackforestautomotive.com",
]);

/** Extra allowlist from the desk (comma- or space-separated full origins). */
export function shopOrigins(env = process.env) {
  const out = new Set(SHOP_ORIGINS);
  const raw = String(env.LABELS_CORS_ORIGINS || "").trim();
  if (!raw) return out;
  for (const piece of raw.split(/[\s,]+/)) {
    const origin = piece.trim();
    if (origin) out.add(origin);
  }
  return out;
}

/** Desk (Chrome / Firefox) backgrounds send these Origins on Create RO print. */
export { isDeskExtensionOrigin };

/** Labels editor served by this process on loopback. */
export function isLoopbackPageOrigin(origin) {
  try {
    const url = new URL(String(origin || ""));
    if (url.protocol !== "http:") return false;
    const host = url.hostname.toLowerCase();
    return host === "127.0.0.1" || host === "localhost" || host === "[::1]" || host === "::1";
  } catch {
    return false;
  }
}

/** A page of another program on this computer: same loopback names, another port. */
export function isOtherLocalPage(origin, port, env = process.env) {
  return isLoopbackPageOrigin(origin) && Number(new URL(origin).port || 80) !== Number(port) && !shopOrigins(env).has(origin);
}

function writePath(pathname) {
  return (
    pathname === "/api/print" ||
    pathname === "/api/print-ro" ||
    pathname === "/api/labels" ||
    pathname === "/api/update-desk-extension"
  );
}

/**
 * Shop-site Labels page (layout editor + print) talks to this desk service.
 * Live Create RO print is the installed Black Forest Desk extension only.
 * Shop may dry-run /api/print-ro; real print stays off the shop Origin.
 * Print and label save need a trusted Origin. A missing Origin is refused.
 * Lock/gate never goes through this server.
 */
export function corsAllowed(
  origin,
  method,
  pathname,
  query,
  env = process.env,
  deskOrigins,
) {
  const read = method === "GET" || method === "OPTIONS";
  const write = method === "POST" || method === "PUT" || method === "OPTIONS";
  const value = String(origin || "").trim();

  // Finding the installed Desk reads browser profiles, so rule out the path and method first.
  const deskPath = pathname === "/api/prove" ? read : pathname === "/api/print-ro" && write;
  if (deskPath && isDeskExtensionOrigin(value, deskOrigins)) return true;

  if (isLoopbackPageOrigin(value)) {
    if (pathname === "/api/printer" || pathname === "/api/qr") return read;
    if (pathname === "/api/labels") return read || method === "PUT" || method === "OPTIONS";
    if (pathname === "/api/print" || pathname === "/api/update-desk-extension") return write;
    return false;
  }

  if (!shopOrigins(env).has(value)) return false;
  if (pathname === "/api/printer") return read;
  if (pathname === "/api/qr") return read;
  if (pathname === "/api/labels") return read || method === "PUT" || method === "OPTIONS";
  if (pathname === "/api/print") return write;
  if (pathname === "/api/print-ro") {
    const dry = query.get("dryRun") === "1" || query.get("dryRun") === "true";
    return dry && (method === "POST" || method === "OPTIONS");
  }
  return false;
}

/** Print, label save and the Desk update refuse a caller that sent no Origin. */
export function writeOriginAllowed(
  origin,
  method,
  pathname,
  query,
  env = process.env,
  deskOrigins,
) {
  if (!writePath(pathname)) return true;
  if (method !== "POST" && method !== "PUT") return true;
  const value = String(origin || "").trim();
  if (!value) return false;
  return corsAllowed(value, method, pathname, query, env, deskOrigins);
}

/** Whether this server build allows the shop origin to POST layout prints. */
export function shopPrintCorsEnabled(env = process.env) {
  const q = new URLSearchParams();
  for (const origin of shopOrigins(env)) {
    if (corsAllowed(origin, "POST", "/api/print", q, env)) return true;
  }
  return false;
}
