(() => {
  if (window.__bfToolsTauriInjected) return;
  window.__bfToolsTauriInjected = true;

  function requestUrl(input) {
    if (typeof input === "string") return input;
    if (input && typeof input.url === "string") return input.url;
    try {
      return String(input);
    } catch {
      return "";
    }
  }

  function isShopUrl(url) {
    return /shop\.blackforestautomotive\.com/i.test(String(url || ""));
  }

  function bodyText(body) {
    if (body == null) return "";
    if (typeof body === "string") return body;
    if (typeof URLSearchParams !== "undefined" && body instanceof URLSearchParams) {
      return body.toString();
    }
    return "";
  }

  function looksLikeLock(url, method, body) {
    if (String(method || "GET").toUpperCase() !== "POST") return false;
    const u = String(url || "");
    const b = String(body || "");
    return /lockShop|\/api\/.*lock/i.test(u) || /"lock"|lockShop/i.test(b);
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

  function maybeUnlockCreds(url, method, body) {
    if (!isShopUrl(url)) return;
    if (looksLikeLock(url, method, bodyText(body))) {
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
    const hasUnlockOk =
      (text.indexOf('"ok":true') !== -1 || text.indexOf('"ok": true') !== -1) &&
      text.indexOf("person") !== -1;
    if (!hasWidget && !hasToken && !hasUnlockOk) return;
    emit("shop_unlock_json", { body: text.slice(0, 8192) });
  }

  const originalFetch = window.fetch.bind(window);
  window.fetch = async (...args) => {
    const input = args[0];
    const init = args[1] || {};
    const url = requestUrl(input);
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
              if (looksLikeLock(url, method, "")) emit("shop_lock", {});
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
    this.__bfMethod = method;
    this.__bfUrl = url;
    return xhrOpen.call(this, method, url, ...rest);
  };
  XMLHttpRequest.prototype.send = function (...args) {
    try {
      maybeUnlockCreds(this.__bfUrl, this.__bfMethod, args[0]);
    } catch (_) {}
    this.addEventListener("load", function () {
      try {
        if (looksLikeLock(this.__bfUrl, this.__bfMethod, "")) emit("shop_lock", {});
      } catch (_) {}
      try {
        maybeUnlockJson(this.responseText);
      } catch (_) {}
    });
    return xhrSend.apply(this, args);
  };

  window.blackForestTools = {
    checkForDesktopUpdates: () => emit("check_for_updates", {}),
  };
})();
