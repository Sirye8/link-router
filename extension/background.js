// Link Router: keeps the connection to the desktop app and passes messages.
// It holds no rules. The desktop engine decides everything; this worker only
// stores what the pages need to know which clicks to hold.

const HOST = "com.linkrouter.host";
const MENU_ID = "open-in-app";

let port = null;
let nextReq = 1;
const waiting = new Map(); // req -> { resolve, onWorking }
let state = { connected: false, routing_on: false, paused_until: null, bypass_key: "alt", sites: [], private_windows: false, error: null };

function publish() {
  chrome.storage.local.set({ lr: state });
  const on = state.connected && state.routing_on;
  const suffix = on ? "" : "-off";
  chrome.action.setIcon({ path: { 16: `icons/icon${suffix}-16.png`, 32: `icons/icon${suffix}-32.png` } });
  let title = "Link Router";
  if (!state.connected) title += ": not connected";
  else if (state.paused_until) title += ": paused";
  else if (!state.routing_on) title += ": off";
  chrome.action.setTitle({ title });
  updateMenu();
}

function patterns(sites) {
  if (!sites) return ["http://*/*", "https://*/*"];
  const out = [];
  for (const s of sites) {
    if (s.startsWith("*.")) out.push(`*://${s}/*`, `*://${s.slice(2)}/*`);
    else out.push(`*://${s}/*`);
  }
  return out;
}

function updateMenu() {
  const visible = state.connected && state.routing_on && (state.sites === null || state.sites.length > 0);
  const props = { title: "Open in desktop application", contexts: ["link"], visible };
  if (visible) props.targetUrlPatterns = patterns(state.sites);
  chrome.contextMenus.update(MENU_ID, props, () => void chrome.runtime.lastError);
}

function connect() {
  if (port) return;
  try {
    port = chrome.runtime.connectNative(HOST);
  } catch (e) {
    disconnected(String(e));
    return;
  }
  port.onMessage.addListener(onHostMessage);
  port.onDisconnect.addListener(() => {
    const why = chrome.runtime.lastError ? chrome.runtime.lastError.message : "The helper stopped.";
    port = null;
    disconnected(why);
    setTimeout(connect, 5000);
  });
}

function disconnected(error) {
  state = { ...state, connected: false, error };
  for (const [, w] of waiting) w.resolve({ type: "error", message: error });
  waiting.clear();
  publish();
}

// ---- updates ----

let reloading = false;

/**
 * Updating the desktop app replaces this extension's files, but the browser
 * keeps running the old ones. The manifest is read from the folder each time,
 * so a different version there means it is time to reload.
 */
async function reloadIfUpdated() {
  if (reloading) return;
  reloading = true;
  try {
    const onDisk = async () => (await (await fetch(chrome.runtime.getURL("manifest.json"), { cache: "no-store" })).json()).version;
    const version = await onDisk();
    const { reloadedFor } = await chrome.storage.local.get("reloadedFor");
    // Tried once already: the browser did not take that version, so don't go round in circles.
    if (version === chrome.runtime.getManifest().version || version === reloadedFor) return;
    // Let the installer finish copying, and any link being opened finish too.
    do await new Promise((r) => setTimeout(r, 2000));
    while (waiting.size);
    await chrome.storage.local.set({ reloadedFor: await onDisk() });
    chrome.runtime.reload();
  } catch (_) {
    // The files are being replaced right now. The next message from the helper tries again.
  } finally {
    reloading = false;
  }
}

function onHostMessage(msg) {
  if (msg.req === 0) {
    reloadIfUpdated();
    if (msg.type === "state") {
      state = msg.connected
        ? { connected: true, error: null, ...msg.state }
        : { ...state, connected: false, error: msg.error || "The desktop app is not running." };
      publish();
    }
    return;
  }
  const w = waiting.get(msg.req);
  if (!w) return;
  if (msg.type === "working") {
    if (w.onWorking) w.onWorking();
    return;
  }
  waiting.delete(msg.req);
  w.resolve(msg);
}

/** Sends a request to the helper and resolves with its reply. */
function ask(body, onWorking) {
  connect();
  return new Promise((resolve) => {
    if (!port) return resolve({ type: "error", message: state.error || "Not connected." });
    const req = nextReq++;
    waiting.set(req, { resolve, onWorking });
    try {
      port.postMessage({ req, body });
    } catch (e) {
      waiting.delete(req);
      resolve({ type: "error", message: String(e) });
    }
  });
}

// ---- the "Open in" popup ----

// A site gets a rest after the popup showed there this often in this time.
const SHOW_LIMIT = 3;
const SHOW_WINDOW = 10 * 60000; // ms

/**
 * What the popup did on each site: { times: [when it showed], rest: when its
 * rest began or 0 }. Kept in memory by the browser and gone when it closes.
 */
const readShown = async () => (await chrome.storage.session.get("shown")).shown || {};
const restLength = () => (state.ask_again_minutes ?? 30) * 60000;

/** When the rest of a site ends, or 0 if the popup may show. */
function restsUntil(entry) {
  const until = entry && entry.rest ? entry.rest + restLength() : 0;
  return until > Date.now() ? until : 0;
}
const recentTimes = (entry) => (entry ? entry.times.filter((t) => Date.now() - t < SHOW_WINDOW) : []);

let lastChange = Promise.resolve();
/** Changes the record, one change at a time so that two tabs don't undo each other's. */
function changeShown(change) {
  lastChange = lastChange
    .then(async () => {
      const shown = await readShown();
      change(shown);
      for (const k in shown) if (!restsUntil(shown[k]) && !recentTimes(shown[k]).length) delete shown[k];
      await chrome.storage.session.set({ shown });
    })
    .catch(() => {});
  return lastChange;
}

/** Counts one popup. The last one allowed starts the rest. */
const countShown = (key) =>
  changeShown((shown) => {
    if (!restLength() || restsUntil(shown[key])) return;
    const times = [...recentTimes(shown[key]), Date.now()];
    shown[key] = times.length >= SHOW_LIMIT ? { times: [], rest: Date.now() } : { times, rest: 0 };
  });

const startRest = (key) => changeShown((shown) => (shown[key] = { times: [], rest: Date.now() }));

// Invitations can be lost by staying in the browser, so they are counted apart from the rest of the site.
const keyOf = (r) => (r.sensitive ? `${r.choice.site} ${r.choice.key}` : r.choice.site);

/** For the toolbar popup: how the page at `url` stands, and how many sites are resting. */
async function cooldown(url) {
  await lastChange;
  const shown = await readShown();
  const r = url ? await ask({ type: "explain", url }) : {};
  const key = r.type === "explained" && r.app && r.choice ? keyOf(r) : null;
  const entry = shown[key];
  return {
    key,
    shown: recentTimes(entry).length,
    limit: SHOW_LIMIT,
    minutes: SHOW_WINDOW / 60000,
    until: restsUntil(entry),
    off: !restLength(),
    resting: Object.values(shown).filter(restsUntil).length,
  };
}

/** What the popup on a page needs, or null if it should not appear. `showing`: one is still waiting there. */
async function offerFor(url, inside, showing) {
  const r = await ask({ type: "explain", url });
  const c = r.type === "explained" && r.app && r.choice;
  if (!c || c.quiet || c.clicks === "browser") return null;
  // These open the app from elsewhere. Moving around the site itself is no reason to ask.
  if (c.clicks !== "ask" && inside) return null;
  const key = keyOf(r);
  await lastChange;
  if (!showing && restsUntil((await readShown())[key])) return null;
  return { app: r.app, kind: r.kind, site: c.site, links: c.key, mark: key };
}

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  switch (msg.type) {
    case "route": {
      const tab = sender.tab;
      const working = () => tab && chrome.tabs.sendMessage(tab.id, { type: "working", cid: msg.cid }, { frameId: sender.frameId }).catch(() => {});
      ask({ type: "route", url: msg.url, bypass: false, private: !!msg.private, menu: false, page: msg.page || null }, working).then((r) =>
        sendResponse({ handled: r.type === "routed" && r.handled, text: r.text || r.message || "" })
      );
      return true;
    }
    case "open-tab": {
      // A middle click that the page could not repeat: open it as the browser would.
      const tab = sender.tab;
      chrome.tabs.create({ url: msg.url, active: false, openerTabId: tab && tab.id, index: tab ? tab.index + 1 : undefined });
      return false;
    }
    case "offer":
      offerFor(msg.url, !!msg.inside, !!msg.showing).then(sendResponse, () => sendResponse(null));
      return true;
    case "asked":
      countShown(msg.mark);
      return false;
    case "quiet":
      startRest(msg.host);
      return false;
    case "cooldown":
      cooldown(msg.url).then(sendResponse, () => sendResponse(null));
      return true;
    case "cooldown-reset":
      changeShown((shown) => {
        for (const k in shown) if (!msg.key || k === msg.key) delete shown[k];
      }).then(() => sendResponse(true));
      return true;
    case "host":
      ask(msg.body).then(sendResponse);
      return true;
    case "state":
      sendResponse(state);
      return false;
    case "reconnect":
      if (port) {
        try { port.disconnect(); } catch (_) {}
        port = null;
      }
      connect();
      sendResponse(true);
      return false;
  }
  return false;
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId !== MENU_ID || !info.linkUrl) return;
  const r = await ask({ type: "route", url: info.linkUrl, bypass: false, private: !!(tab && tab.incognito), menu: true });
  if (!(r.type === "routed" && r.handled)) {
    chrome.tabs.create({ url: info.linkUrl, openerTabId: tab && tab.id, index: tab ? tab.index + 1 : undefined });
  }
});

function setup() {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: MENU_ID, title: "Open in desktop application", contexts: ["link"], visible: false }, () => void chrome.runtime.lastError);
    connect();
    publish();
  });
}

chrome.runtime.onInstalled.addListener(setup);
chrome.runtime.onStartup.addListener(setup);
connect();
