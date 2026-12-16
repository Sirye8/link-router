// Link Router: holds clicks on links to sites the desktop app has rules for,
// and asks it what to do. Everything else is left alone. If the app routes
// the link the page stays as it is; otherwise the click is repeated exactly
// as it was, so the browser opens it in the same tab, window and container.
(() => {
  const FIRST_LIMIT = 1500; // ms to wait for an answer
  const WORKING_LIMIT = 12000; // ms once the app says it is following a short link

  let st = null;
  const incognito = chrome.extension.inIncognitoContext;
  const replayed = new WeakSet();
  const extenders = new Map(); // cid -> fn that extends the wait

  chrome.storage.local.get("lr").then((v) => (st = v.lr || null), () => {});
  chrome.storage.onChanged.addListener((c, area) => {
    if (area === "local" && c.lr) st = c.lr.newValue;
  });
  chrome.runtime.onMessage.addListener((msg) => {
    if (msg.type === "working" && extenders.has(msg.cid)) extenders.get(msg.cid)();
  });

  function active() {
    if (!st || !st.connected || !st.routing_on) return false;
    if (st.paused_until && st.paused_until * 1000 > Date.now()) return false;
    return !incognito || st.private_windows;
  }

  function onList(host) {
    if (st.sites === null) return true;
    host = host.toLowerCase();
    return st.sites.some((s) => (s.startsWith("*.") ? host === s.slice(2) || host.endsWith(s.slice(1)) : host === s));
  }

  function linkOf(event) {
    for (const n of event.composedPath()) {
      if (!(n instanceof Element) || n.localName !== "a") continue;
      const raw = typeof n.href === "string" ? n.href : n.href && n.href.baseVal;
      if (!raw || n.hasAttribute("download")) return null;
      try {
        const url = new URL(raw, document.baseURI);
        return url.protocol === "http:" || url.protocol === "https:" ? { anchor: n, url } : null;
      } catch (_) {
        return null;
      }
    }
    return null;
  }

  function replay(e, withoutAlt) {
    const copy = new MouseEvent(e.type, {
      bubbles: true, cancelable: true, composed: true, view: window, detail: e.detail,
      screenX: e.screenX, screenY: e.screenY, clientX: e.clientX, clientY: e.clientY,
      ctrlKey: e.ctrlKey, shiftKey: e.shiftKey, altKey: withoutAlt ? false : e.altKey, metaKey: e.metaKey,
      button: e.button, buttons: e.buttons, relatedTarget: e.relatedTarget,
    });
    replayed.add(copy);
    const target = e.composedPath()[0] || e.target;
    const notCancelled = target.dispatchEvent(copy);
    return notCancelled;
  }

  function ask(url) {
    const cid = Math.random().toString(36).slice(2);
    return new Promise((resolve) => {
      let timer = setTimeout(() => done(false), FIRST_LIMIT);
      const done = (handled) => {
        clearTimeout(timer);
        extenders.delete(cid);
        resolve(handled);
      };
      extenders.set(cid, () => {
        clearTimeout(timer);
        timer = setTimeout(() => done(false), WORKING_LIMIT);
      });
      chrome.runtime
        .sendMessage({ type: "route", url, private: incognito, cid })
        .then((r) => done(!!(r && r.handled)), () => done(false));
    });
  }

  function onClick(e) {
    if (replayed.has(e) || !e.isTrusted || e.defaultPrevented) return;
    if (e.type === "click" && e.button !== 0) return;
    if (e.type === "auxclick" && e.button !== 1) return;
    if (!active()) return;
    const link = linkOf(e);
    if (!link || !onList(link.url.hostname)) return;

    // With the bypass key turned off, Alt-click keeps its usual meaning (download).
    if (e.altKey && st.bypass_key !== "alt") return;

    e.preventDefault();
    e.stopImmediatePropagation();

    if (e.altKey) {
      // On these sites Alt opens the link in the browser instead of the app.
      replay(e, true);
      return;
    }
    ask(link.url.href).then((handled) => {
      if (handled) return;
      const notCancelled = replay(e, false);
      // The browser does not open a new tab for a repeated middle click; ask the extension to.
      if (e.type === "auxclick" && notCancelled) chrome.runtime.sendMessage({ type: "open-tab", url: link.url.href }).catch(() => {});
    });
  }

  window.addEventListener("click", onClick, true);
  window.addEventListener("auxclick", onClick, true);
})();
