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

function onHostMessage(msg) {
  if (msg.req === 0) {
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

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  switch (msg.type) {
    case "route": {
      const tab = sender.tab;
      const working = () => tab && chrome.tabs.sendMessage(tab.id, { type: "working", cid: msg.cid }, { frameId: sender.frameId }).catch(() => {});
      ask({ type: "route", url: msg.url, bypass: false, private: !!msg.private, menu: false }, working).then((r) =>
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
