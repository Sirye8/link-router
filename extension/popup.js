// Link Router popup: status, the current page, recent links and pause controls.
const $ = (id) => document.getElementById(id);
const host = (body) => chrome.runtime.sendMessage({ type: "host", body });

function untilText(t) {
  const left = Math.max(0, Math.round((t * 1000 - Date.now()) / 60000));
  if (left < 60) return `${left} min`;
  const at = new Date(t * 1000);
  return left < 24 * 60 ? `${Math.floor(left / 60)} h ${left % 60} min` : at.toLocaleString();
}

async function showState() {
  const st = await chrome.runtime.sendMessage({ type: "state" });
  const paused = st.paused_until && st.paused_until * 1000 > Date.now();
  let text, dot;
  if (!st.connected) {
    text = "Not connected to the desktop app. Links open in this browser as usual.";
    dot = "bad";
  } else if (paused) {
    text = `Paused for ${untilText(st.paused_until)}. Links open in this browser.`;
    dot = "warn";
  } else if (!st.routing_on) {
    text = "Routing is off in the desktop app.";
    dot = "warn";
  } else {
    const n = st.sites === null ? "every site" : `${st.sites.length} site${st.sites.length === 1 ? "" : "s"}`;
    text = `On. Watching links to ${n}.`;
    dot = "ok";
  }
  $("status").textContent = text;
  $("dot").className = `dot ${dot}`;
  $("dot").title = text;
  $("error").hidden = !st.error || st.connected;
  $("error").textContent = st.error || "";
  $("reconnect-row").hidden = st.connected;
  $("pause-row").hidden = !st.connected || paused || !st.routing_on;
  $("resume-row").hidden = !st.connected || !paused;
  return st;
}

const CLICKS = [
  ["ask", "Ask in a popup"],
  ["app", "Open the app"],
  ["app-from-other-sites", "App, except on the site"],
  ["browser", "Stay in the browser"],
];
let page = null; // the choice block of the last "explained" reply

function explainClicks(r) {
  const app = r.app || r.destination;
  if (!r.opens_app) return "Links like this stay in this browser.";
  if (!r.app) return `${r.destination} is not installed, so links like this stay in this browser.`;
  switch (r.choice && r.choice.clicks) {
    case "ask": return `Links like this open here, and a small popup offers ${app}.`;
    case "browser": return `Links like this stay in this browser. A rule for ${app} exists.`;
    case "app-from-other-sites": return `Links like this open in ${app}, except when clicked on the site itself.`;
    default: return `Links like this open in ${app}.`;
  }
}

function fill(select, found) {
  const options = [["", "No choice of its own"], ...CLICKS].map(([value, text]) => {
    const o = document.createElement("option");
    o.value = value;
    o.textContent = found && found.until && found.clicks === value ? `${text} (${untilText(found.until)} left)` : text;
    return o;
  });
  select.replaceChildren(...options);
  select.value = found ? found.clicks : "";
}

function showChoices(r, tab) {
  page = r.type === "explained" && r.app && !tab.incognito ? r.choice : null;
  $("choices").hidden = !page;
  if (!page) return;
  $("site-label").textContent = `Links to ${page.site}`;
  $("kind-label").textContent = `Only: ${r.kind}`;
  fill($("for-site"), page.for_site);
  fill($("for-links"), page.for_links);
}

async function choose(select, scope) {
  const clicks = select.value || null;
  const r = await host({ type: "choose", scope, clicks, length: clicks ? $("length").value : "forever" });
  $("choice-error").hidden = r.type === "done";
  $("choice-error").textContent = r.message || "Not saved.";
  refresh();
}

async function showPage(st) {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab || !tab.url || !/^https?:/.test(tab.url)) {
    $("site").textContent = "—";
    $("explain").textContent = "Not a web page.";
    return;
  }
  $("site").textContent = new URL(tab.url).hostname;
  if (!st.connected) return;
  const r = await host({ type: "explain", url: tab.url });
  if (r.type === "explained") {
    $("explain").textContent = explainClicks(r);
  } else {
    $("explain").textContent = r.message || "";
  }
  showChoices(r, tab);
}

async function showStatus(st) {
  if (!st.connected) return;
  const r = await host({ type: "status" });
  if (r.type !== "status") return;
  $("version").textContent = `v${r.version}`;
  const list = $("recent");
  list.textContent = "";
  for (const line of r.recent.slice(0, 5)) {
    const li = document.createElement("li");
    li.textContent = line;
    list.append(li);
  }
  if (!r.recent.length) list.innerHTML = '<li class="muted">None yet</li>';
}

async function refresh() {
  const st = await showState();
  await Promise.all([showPage(st), showStatus(st)]);
}

document.querySelectorAll("[data-pause]").forEach((b) =>
  b.addEventListener("click", async () => {
    await host({ type: "pause", choice: b.dataset.pause });
    setTimeout(refresh, 300);
  })
);
$("for-site").addEventListener("change", (e) => choose(e.target, { site: page.site }));
$("for-links").addEventListener("change", (e) => choose(e.target, { links: page.key }));
$("resume").addEventListener("click", async () => {
  await host({ type: "resume" });
  setTimeout(refresh, 300);
});
$("reconnect").addEventListener("click", async () => {
  await chrome.runtime.sendMessage({ type: "reconnect" });
  setTimeout(refresh, 1500);
});
$("settings").addEventListener("click", async () => {
  await host({ type: "open_settings" });
  window.close();
});
chrome.storage.onChanged.addListener((c, area) => area === "local" && c.lr && showState());
refresh();
