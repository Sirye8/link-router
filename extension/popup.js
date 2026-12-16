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
    $("explain").textContent = r.opens_app
      ? `Links like this open in ${r.destination}${r.rule ? ` (${r.rule})` : ""}.`
      : `Links like this stay in this browser.`;
  } else {
    $("explain").textContent = r.message || "";
  }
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
