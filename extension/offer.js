// Link Router: a small popup that offers to open the current page in its app.
// The page itself has already opened normally. It appears once per site until
// the wait set in the desktop app is over, and goes away by itself.
(() => {
  const lr = globalThis.linkRouter;
  if (!lr || window !== window.top) return;

  const SHOWN_FOR = 12000; // ms, unless the mouse or keyboard is in it
  const LENGTHS = [["once", "Just this once"], ["1h", "For 1 hour"], ["tomorrow", "Until tomorrow"], ["forever", "Always"]];
  let card = null; // removes the popup
  let turn = 0; // the latest address looked at

  const CSS = `
    :host { all: initial; }
    .card { position: fixed; top: 16px; right: 16px; z-index: 2147483647; box-sizing: border-box; width: 304px; max-width: calc(100vw - 32px);
      padding: 14px; border-radius: 10px; font: 13px/1.4 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; color-scheme: light dark;
      color: light-dark(#1b1b1f, #f1f1f4); background: light-dark(#ffffff, #26262b); border: 1px solid light-dark(#dcdce2, #3d3d45);
      box-shadow: 0 8px 28px rgb(0 0 0 / .22); animation: in .18s ease-out; }
    .card.out { opacity: 0; transition: opacity .15s; }
    @keyframes in { from { opacity: 0; transform: translateY(-8px); } }
    @media (prefers-reduced-motion: reduce) { .card { animation: none; } .card.out { transition: none; } }
    .title { font-size: 14px; font-weight: 600; margin-right: 28px; overflow-wrap: anywhere; }
    .about { color: light-dark(#5d5d68, #a9a9b4); font-size: 12px; margin: 1px 28px 12px 0; overflow-wrap: anywhere; }
    .row { display: flex; gap: 8px; }
    button, select { font: inherit; color: inherit; box-sizing: border-box; min-height: 32px; border-radius: 6px; cursor: pointer;
      border: 1px solid light-dark(#cfcfd8, #4b4b55); background: light-dark(#f7f7f9, #323239); }
    button { flex: 1; padding: 0 10px; }
    button:hover, select:hover { background: light-dark(#ededf1, #3b3b43); }
    button.main { color: #fff; background: #5050dc; border-color: transparent; font-weight: 600; }
    button.main:hover { background: #4343c4; }
    button:focus-visible, select:focus-visible { outline: 2px solid light-dark(#5050dc, #a5a5ff); outline-offset: 2px; }
    button.x { position: absolute; top: 8px; right: 8px; flex: none; width: 28px; min-height: 28px; padding: 0; border: 0; background: none; font-size: 16px; line-height: 1; }
    button.x:hover { background: light-dark(#ededf1, #3b3b43); }
    label { display: block; margin-top: 12px; font-size: 12px; color: light-dark(#5d5d68, #a9a9b4); }
    select { display: block; width: 100%; margin-top: 4px; padding: 0 8px; }
    [hidden] { display: none !important; }`;

  function el(tag, props, ...children) {
    const e = Object.assign(document.createElement(tag), props);
    e.append(...children);
    return e;
  }

  const options = (list) => list.map(([value, text]) => el("option", { value, textContent: text }));

  function show(offer, url) {
    if (card) card();
    const host = document.createElement("link-router-offer");
    // Closed, and only real clicks count, so the page can't press the buttons.
    const root = host.attachShadow({ mode: "closed" });
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(CSS);
    root.adoptedStyleSheets = [sheet];

    const kind = offer.kind || "Links";
    const title = el("div", { className: "title", textContent: `Open in ${offer.app}?` });
    const about = el("div", { className: "about", textContent: `${kind} \u00b7 ${offer.site}` });
    const length = el("select", {}, ...options(LENGTHS));
    const scope = el("select", {}, ...options([["site", `Every link to ${offer.site}`], ["links", `Only this kind: ${kind}`]]));
    const scopeRow = el("label", { hidden: true }, "Applies to", scope);
    const yes = el("button", { className: "main", type: "button", textContent: `Open in ${offer.app}` });
    const no = el("button", { type: "button", textContent: "Stay here" });
    const close = el("button", { className: "x", type: "button", textContent: "\u00d7", ariaLabel: "Close" });
    const body = el("div", {}, el("div", { className: "row" }, yes, no));
    // Choices made in a private window would leave its sites in the settings.
    if (!lr.incognito) body.append(el("label", {}, "Remember", length), scopeRow);
    const box = el("div", { className: "card", role: "region", ariaLabel: "Link Router" }, close, title, about, body);
    title.setAttribute("role", "status");
    root.append(box);

    let timer = 0;
    const remove = () => {
      clearTimeout(timer);
      host.remove();
      if (card === remove) card = null;
    };
    const fade = () => {
      box.classList.add("out");
      timer = setTimeout(remove, 160);
    };
    const wait = (ms) => {
      clearTimeout(timer);
      timer = setTimeout(fade, ms);
    };
    const hold = () => clearTimeout(timer);
    const resume = () => wait(SHOWN_FOR / 2);
    card = remove;
    box.addEventListener("pointerenter", hold);
    box.addEventListener("focusin", hold);
    box.addEventListener("pointerleave", () => root.activeElement || resume());
    box.addEventListener("focusout", (e) => e.relatedTarget || box.matches(":hover") || resume());
    box.addEventListener("keydown", (e) => {
      e.stopPropagation();
      if (e.key === "Escape") fade();
    });

    const say = (text, detail, ms) => {
      title.textContent = text;
      about.textContent = detail;
      body.hidden = true;
      wait(ms);
    };
    const app = (message) => chrome.runtime.sendMessage({ type: "host", body: message });

    async function answer(clicks) {
      body.inert = true;
      try {
        if (length.value !== "once") {
          const r = await app({ type: "choose", scope: { [scope.value]: scope.value === "site" ? offer.site : offer.links }, clicks, length: length.value });
          if (r.type !== "done") return say("Not saved", r.message || "The desktop app did not answer.", 6000);
        }
        if (clicks === "browser") return fade();
        const r = await app({ type: "route", url, bypass: false, private: lr.incognito, menu: true });
        if (r.handled) say(`Opened in ${offer.app}`, "This page stays open here.", 2500);
        else say(`${offer.app} didn't open`, r.text || r.message || "", 6000);
      } catch (_) {
        say("Link Router was updated", "Reload this page to use it.", 6000);
      }
    }
    const on = (e, f) => e.addEventListener("click", (ev) => ev.isTrusted && f());
    on(yes, () => answer("app"));
    on(no, () => answer("browser"));
    on(close, fade);
    length.addEventListener("change", () => (scopeRow.hidden = length.value === "once"));

    document.documentElement.append(host);
    wait(SHOWN_FOR);
  }

  const domReady = () =>
    document.readyState === "loading" ? new Promise((r) => document.addEventListener("DOMContentLoaded", r, { once: true })) : Promise.resolve();
  /** A tab opened in the background asks when the user gets to it. */
  const visible = () =>
    document.visibilityState === "visible"
      ? Promise.resolve()
      : new Promise((resolve) => {
          const look = () => {
            if (document.visibilityState !== "visible") return;
            document.removeEventListener("visibilitychange", look);
            resolve();
          };
          document.addEventListener("visibilitychange", look);
        });

  /** Looks at an address the user arrived at. `inside`: from the same site. */
  async function consider(url, inside) {
    const mine = ++turn;
    try {
      await lr.ready;
      if (!lr.mayOffer(new URL(url).hostname)) return;
      await domReady();
      await visible();
      if (mine !== turn) return;
      const offer = await chrome.runtime.sendMessage({ type: "offer", url, inside });
      if (!offer || mine !== turn) return;
      chrome.runtime.sendMessage({ type: "asked", mark: offer.mark }).catch(() => {});
      show(offer, url);
    } catch (_) {
      // The extension was reloaded; this page keeps the old script until it is reloaded too.
    }
  }

  let from = "";
  try {
    from = new URL(document.referrer).hostname;
  } catch (_) {}
  let seen = location.href.split("#")[0];
  consider(location.href, from === location.hostname);

  // Sites such as Spotify change the address without loading a new page.
  function moved() {
    const now = location.href.split("#")[0];
    if (now === seen) return;
    seen = now;
    if (card) card();
    consider(location.href, true);
  }
  if (window.navigation) window.navigation.addEventListener("currententrychange", moved);
  window.addEventListener("popstate", moved);
})();
