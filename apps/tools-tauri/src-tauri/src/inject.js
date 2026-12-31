(() => {
  if (window.__bfToolsTauriInjected) return;
  window.__bfToolsTauriInjected = true;

  // Shop Print hardcodes :8080 (Electron). Solo Tauri also serves :8080; dual-run uses :8081.
  const LABELS_PORT = Number(window.__BF_LABELS_PORT__) || 8080;

  function rewriteLabelsUrl(url) {
    const s = String(url || "");
    if (!/127\.0\.0\.1:8080|localhost:8080|\[::1\]:8080/i.test(s)) return s;
    if (LABELS_PORT === 8080) return s;
    return s
      .replace(/127\.0\.0\.1:8080/gi, `127.0.0.1:${LABELS_PORT}`)
      .replace(/localhost:8080/gi, `localhost:${LABELS_PORT}`)
      .replace(/\[::1\]:8080/gi, `[::1]:${LABELS_PORT}`);
  }

  function requestUrl(input) {
    if (typeof input === "string") return rewriteLabelsUrl(input);
    if (input && typeof input.url === "string") return rewriteLabelsUrl(input.url);
    try {
      return rewriteLabelsUrl(String(input));
    } catch {
      return "";
    }
  }

  function isShopUrl(url) {
    return /shop\.blackforestautomotive\.com/i.test(String(url || ""));
  }

  function isLabelsApi(url) {
    try {
      const parsed = new URL(String(url || ""), "http://127.0.0.1");
      const host = parsed.hostname.replace(/^\[|\]$/g, "");
      const port = Number(parsed.port || (parsed.protocol === "https:" ? 443 : 80));
      return (
        (host === "127.0.0.1" || host === "localhost" || host === "::1") &&
        port === LABELS_PORT &&
        parsed.pathname.startsWith("/api/")
      );
    } catch {
      return false;
    }
  }

  /** Shop Print in this window sends the local Labels secret. Never logs it. */
  function withLabelsSecret(input, init) {
    const url = requestUrl(input);
    if (!isLabelsApi(url)) return [input, init];
    const secret = String(window.__BF_LABELS_SECRET__ || "");
    if (!secret) return [input, init];
    const headers = new Headers((init && init.headers) || (input && input.headers) || undefined);
    headers.set("x-blackforest-bridge-secret", secret);
    if (typeof input === "string" || !input) {
      return [input, { ...(init || {}), headers }];
    }
    return [new Request(input, { ...(init || {}), headers }), undefined];
  }

  function bodyText(body) {
    if (body == null) return "";
    if (typeof body === "string") return body;
    if (typeof URLSearchParams !== "undefined" && body instanceof URLSearchParams) {
      return body.toString();
    }
    return "";
  }

  // Electron src/lock-detect.js — must not match unlockShop / mint / exchange.
  function looksLikeLockRequest(url, method, body) {
    if (String(method || "GET").toUpperCase() !== "POST") return false;
    const hay = `${url || ""}\n${body == null ? "" : String(body)}`;
    if (/unlockShop|widgetToken|widgetExpiresAt/i.test(hay)) return false;
    if (/widget\/logout/i.test(hay)) return true;
    if (/\/api\/widget\/session/i.test(hay)) return false;
    if (
      /\/_serverFn\/462df016712e9460dba3b3206037fe5482e55863b0e6af87f8c2b89dff89fc9a\b/i.test(
        String(url || ""),
      )
    ) {
      return true;
    }
    return /lockShop|clearGateSession/i.test(hay);
  }

  function nativeOriginOk() {
    try {
      const h = String(location.hostname || "");
      return (
        /shop\.blackforestautomotive\.com$/i.test(h) ||
        h === "127.0.0.1" ||
        h === "localhost" ||
        h === "tauri.localhost"
      );
    } catch {
      return false;
    }
  }

  function emit(cmd, payload) {
    try {
      if (!nativeOriginOk()) return;
      if (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) {
        window.__TAURI__.core.invoke(cmd, payload || {});
      }
    } catch (_) {}
  }

  // Tells the app that the shop answered. See offline.rs.
  emit("shop_page_came_up", {});

  function maybeUnlockCreds(url, method, body) {
    if (!isShopUrl(url)) return;
    if (looksLikeLockRequest(url, method, bodyText(body))) {
      emit("shop_lock", {});
      return;
    }
    const text = bodyText(body);
    if (!text || text.indexOf("pin") === -1 || text.indexOf("person") === -1) return;
    emit("shop_unlock_creds", { body: text.slice(0, 4096) });
  }

  function maybeUnlockJson(text) {
    if (typeof text !== "string" || !text) return;
    const hasWidget =
      text.indexOf("widgetToken") !== -1 && text.indexOf("widgetExpiresAt") !== -1;
    const hasToken =
      text.indexOf('"token"') !== -1 &&
      text.indexOf("expiresAt") !== -1 &&
      (text.indexOf("person") !== -1 || text.indexOf("role") !== -1);
    // Electron preload: unlock-ok needs until/kind/mustChange (not bare ok+person).
    const hasUnlockOk =
      (text.indexOf('"ok":true') !== -1 || text.indexOf('"ok": true') !== -1) &&
      text.indexOf("person") !== -1 &&
      (text.indexOf("until") !== -1 ||
        text.indexOf("kind") !== -1 ||
        text.indexOf("mustChange") !== -1);
    if (!hasWidget && !hasToken && !hasUnlockOk) return;
    emit("shop_unlock_json", { body: text.slice(0, 8192) });
  }

  function maybeReportLockResponse(url, method, text) {
    if (String(method || "GET").toUpperCase() !== "POST" || !isShopUrl(url)) return;
    if (looksLikeLockRequest(url, method, "")) {
      emit("shop_lock", {});
      return;
    }
    const bareOk =
      typeof text === "string" &&
      (/^\s*\{\s*"ok"\s*:\s*true\s*\}\s*$/.test(text) ||
        /^\s*\{\s*"ok"\s*:\s*true\s*,\s*"result"\s*:\s*\{\s*"ok"\s*:\s*true\s*\}\s*\}\s*$/.test(
          text,
        ));
    if (bareOk && /lockShop/i.test(String(url || ""))) {
      emit("shop_lock", {});
    }
  }

  const originalFetch = window.fetch.bind(window);
  window.fetch = async (...args) => {
    const signed = withLabelsSecret(args[0], args[1]);
    args[0] = signed[0];
    if (signed[1] !== undefined) args[1] = signed[1];
    let input = args[0];
    const init = args[1] || {};
    const rewritten = requestUrl(input);
    if (typeof input === "string") {
      input = rewritten;
      args[0] = rewritten;
    } else if (input && typeof input.url === "string" && rewritten !== input.url) {
      try {
        args[0] = rewritten;
        input = rewritten;
      } catch (_) {}
    }
    const url = rewritten;
    const method = init.method || (input && input.method) || "GET";
    try {
      maybeUnlockCreds(url, method, init.body);
    } catch (_) {}
    const response = await originalFetch(...args);
    try {
      const clone = response.clone();
      const contentType = clone.headers.get("content-type") || "";
      if (contentType.includes("json") || contentType.includes("text") || !contentType) {
        clone
          .text()
          .then((text) => {
            try {
              maybeReportLockResponse(url, method, text);
            } catch (_) {}
            maybeUnlockJson(text);
          })
          .catch(() => {});
      }
    } catch (_) {}
    return response;
  };

  const xhrOpen = XMLHttpRequest.prototype.open;
  const xhrSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function (method, url, ...rest) {
    const rewritten = rewriteLabelsUrl(url);
    this.__bfMethod = method;
    this.__bfUrl = rewritten;
    return xhrOpen.call(this, method, rewritten, ...rest);
  };
  XMLHttpRequest.prototype.send = function (...args) {
    try {
      if (isLabelsApi(this.__bfUrl)) {
        const secret = String(window.__BF_LABELS_SECRET__ || "");
        if (secret) this.setRequestHeader("x-blackforest-bridge-secret", secret);
      }
    } catch (_) {}
    try {
      maybeUnlockCreds(this.__bfUrl, this.__bfMethod, args[0]);
    } catch (_) {}
    this.addEventListener("load", function () {
      try {
        maybeReportLockResponse(this.__bfUrl, this.__bfMethod, this.responseText);
      } catch (_) {}
      try {
        maybeUnlockJson(this.responseText);
      } catch (_) {}
    });
    return xhrSend.apply(this, args);
  };

  // Electron setWindowOpenHandler / target=_blank — classify via native shell.
  function openClassified(raw) {
    const href = String(raw || "").trim();
    if (!href || href === "about:blank") return "ignore";
    emit("open_classified_url", { url: href });
    return "handled";
  }

  const originalOpen = window.open.bind(window);
  window.open = function (url, target, features) {
    const href = requestUrl(url);
    if (!href) return originalOpen(url, target, features);
    // Shop/auth/external all go through classify; never leave a blank popup.
    openClassified(href);
    return null;
  };

  document.addEventListener(
    "click",
    (event) => {
      try {
        const a = event.target && event.target.closest ? event.target.closest("a[href]") : null;
        if (!a) return;
        const target = String(a.getAttribute("target") || "").toLowerCase();
        if (target !== "_blank" && target !== "_new") return;
        const href = a.href || a.getAttribute("href") || "";
        if (!href) return;
        event.preventDefault();
        event.stopPropagation();
        openClassified(href);
      } catch (_) {}
    },
    true,
  );

  window.blackForestTools = {
    checkForDesktopUpdates: () => emit("check_for_updates", {}),
    openClassifiedUrl: (url) => openClassified(url),
  };
})();
