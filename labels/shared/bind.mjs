/** Loopback by default on every platform. Set LABELS_HOST to override. */
export function labelsHost(env = process.env) {
  const raw = String(env.LABELS_HOST || "").trim();
  return raw || "127.0.0.1";
}
