"use strict";
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const SEARCH_ENGINES = { google: "https://www.google.com/search?q=", ddg: "https://duckduckgo.com/?q=", bing: "https://www.bing.com/search?q=" };
const settings = Object.assign({ search: "google", discardMin: 5, instantSuspend: false, poll: 2000, theme: "neon", blur: true, tabw: 190, sideStart: false, quickKeep: true, bmConfirm: true, showCpu: true, histOn: true }, JSON.parse(localStorage.getItem("gcb.settings") || "{}"));
const saveSettings = () => localStorage.setItem("gcb.settings", JSON.stringify(settings));
const searchUrl = () => SEARCH_ENGINES[settings.search] || SEARCH_ENGINES.google;
const SEARCH_LABELS = { google: "Google'a sorun", ddg: "DuckDuckGo'ya sorun", bing: "Bing'e sorun" };
const updateStartPlaceholder = () => { $("#starturl").placeholder = SEARCH_LABELS[settings.search] || SEARCH_LABELS.google; };
const $ = (s) => document.querySelector(s);
const esc = (s) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

const DEFAULT_QUICK = [
  { n: "YT Music", u: "https://music.youtube.com", keep: true },
  { n: "Spotify", u: "https://open.spotify.com", keep: true },
  { n: "Lumni", u: "https://lumni.live" },
  { n: "Google", u: "https://www.google.com" },
  { n: "Discord", u: "https://discord.com/app", keep: true },
];
let QUICK = JSON.parse(localStorage.getItem("gcb.quick") || "null") || DEFAULT_QUICK;
const saveQuick = () => localStorage.setItem("gcb.quick", JSON.stringify(QUICK));
// Orijinal site logoları (favicon servisi); yüklenmezse harf rozeti
const iconUrl = (u) => `https://www.google.com/s2/favicons?domain=${encodeURIComponent(host(u))}&sz=64`;

let snap = { tabs: [], active: null };
const activeTab = () => snap.tabs.find((t) => t.id === snap.active);

/* ---------- URL çözümleme ---------- */
function resolveInput(raw) {
  const v = raw.trim();
  if (!v) return "";
  if (/^https?:\/\//i.test(v)) return v;
  if (/^(localhost|(\d{1,3}\.){3}\d{1,3})(:\d+)?(\/.*)?$/i.test(v) || /^[\w-]+(\.[\w-]+)+(:\d+)?([/?#].*)?$/.test(v))
    return "https://" + v;
  return searchUrl() + encodeURIComponent(v);
}
const host = (u) => { try { return new URL(u).hostname; } catch { return ""; } };

/* ---------- Sekmeler ---------- */
function render() {
  const tabs = $("#tabs");
  tabs.innerHTML = "";
  for (const t of snap.tabs) {
    const el = document.createElement("div");
    el.className = "tab" + (t.active ? " active" : "") + (t.sleeping ? " sleeping" : "");
    el.draggable = true;
    el.dataset.id = t.id;
    const h = host(t.url);
    el.innerHTML =
      (h ? `<img alt="" src="https://${esc(h)}/favicon.ico" />` : `<img alt="" src="logo.png" />`) +
      `<span class="title">${t.sleeping ? "💤 " : t.keep_awake ? "🔒 " : ""}${esc(t.title || h || "Yeni Sekme")}</span>` +
      (t.url ? `<span class="mute ${t.muted ? "on" : ""}" title="${t.muted ? "Sesi aç (Ctrl+M)" : "Sesi kapat (Ctrl+M)"}">${t.muted ? "🔇" : "🔊"}</span>` : "") +
      `<span class="x" title="Kapat">✕</span>`;
    const img = el.querySelector("img");
    if (img) img.onerror = () => { img.replaceWith(Object.assign(document.createElement("div"), { className: "fav", textContent: (h[0] || "G").toUpperCase() })); };
    el.onclick = (e) => { if (e.target.classList.contains("x") || e.target.classList.contains("mute")) return; invoke("activate_tab", { id: t.id }); };
    el.onauxclick = (e) => { if (e.button === 1) invoke("close_tab", { id: t.id }); };
    const muteBtn = el.querySelector(".mute");
    if (muteBtn) muteBtn.onclick = () => invoke("toggle_mute", { id: t.id });
    el.querySelector(".x").onclick = () => invoke("close_tab", { id: t.id });
    // sürükle-bırak ile sıralama
    el.ondragstart = (e) => { e.dataTransfer.setData("text/plain", String(t.id)); e.dataTransfer.effectAllowed = "move"; };
    el.ondragover = (e) => { e.preventDefault(); el.classList.add("dragover"); };
    el.ondragleave = () => el.classList.remove("dragover");
    el.ondrop = (e) => {
      e.preventDefault(); el.classList.remove("dragover");
      const from = Number(e.dataTransfer.getData("text/plain"));
      if (from === t.id) return;
      const ids = snap.tabs.map((x) => x.id).filter((x) => x !== from);
      ids.splice(ids.indexOf(t.id), 0, from);
      invoke("reorder_tabs", { ids });
    };
    tabs.appendChild(el);
  }
  const a = activeTab();
  const isNew = !a || !a.url;
  $("#start").classList.toggle("show", isNew);
  if (isNew && $("#settings").classList.contains("hidden") && document.activeElement !== $("#url") && document.activeElement !== $("#notes") && document.activeElement !== $("#addurl")) {
    requestAnimationFrame(() => $("#starturl").focus());
  }
  if (document.activeElement !== $("#url")) $("#url").value = a ? a.url : "";
  const has = !!(a && a.url);
  for (const id of ["#btn-back", "#btn-reload", "#btn-sleep"]) $(id).disabled = !has;
  $("#btn-fwd").disabled = !(has || (a && a.can_forward));
  $("#btn-lock").disabled = !a || !a.url;
  $("#btn-lock").classList.toggle("active", !!(a && a.keep_awake));
  $("#btn-lock").innerHTML = a && a.keep_awake ? '<span>🔒</span><b class="lbl">Uyutma Kapalı</b>' : '<span>🔓</span><b class="lbl">Uyutma</b>';
  const sleeping = snap.tabs.filter((t) => t.sleeping).length;
  $("#sleep-state").textContent = `💤 ${sleeping} uyuyor`;
  $("#sleep-state").title = `${sleeping} sekme bellekten silindi (yalnızca URL/başlık duruyor)`;
  renderStar();
}

listen("tabs-changed", (e) => { snap = e.payload; render(); trackHistory(); });
const openUrl = async (url, keep) => {
  const a = activeTab();
  const id = a && !a.url ? a.id : await invoke("new_tab", { url: null });
  await invoke("navigate", { id, url });
  if (keep && settings.quickKeep && !(activeTab() || {}).keep_awake) invoke("toggle_keep_awake", { id });
};

$("#btn-new").onclick = () => invoke("new_tab", { url: null });
$("#btn-back").onclick = () => activeTab() && invoke("nav_action", { id: snap.active, action: "back" });
$("#btn-fwd").onclick = () => activeTab() && invoke("nav_action", { id: snap.active, action: "forward" });
$("#btn-reload").onclick = () => activeTab() && invoke("nav_action", { id: snap.active, action: "reload" });
$("#btn-sleep").onclick = () => activeTab() && invoke("discard_tab", { id: snap.active });
$("#btn-lock").onclick = () => activeTab() && invoke("toggle_keep_awake", { id: snap.active });
const sidebar = $("#sidebar");
function setCollapsed(c) {
  sidebar.classList.toggle("collapsed", c);
  $("#side-toggle").textContent = c ? "»" : "«";
  localStorage.setItem("gcb.collapsed", c ? "1" : "0");
}
const toggleSide = () => setCollapsed(!sidebar.classList.contains("collapsed"));
$("#btn-side").onclick = toggleSide;
$("#side-toggle").onclick = toggleSide;
setCollapsed(settings.sideStart || localStorage.getItem("gcb.collapsed") === "1");

$("#urlform").onsubmit = async (e) => {
  e.preventDefault();
  const url = resolveInput($("#url").value);
  if (!url) return;
  $("#url").blur();
  await openUrl(url);
};
$("#url").onfocus = () => $("#url").select();

$("#startform").onsubmit = async (e) => {
  e.preventDefault();
  const url = resolveInput($("#starturl").value);
  if (!url) return;
  $("#starturl").value = "";
  $("#starturl").blur();
  await openUrl(url);
};

function runShortcut(cmd) {
  const n = snap.tabs.length;
  const idx = snap.tabs.findIndex((t) => t.id === snap.active);
  if (cmd === "new_tab") invoke("new_tab", { url: null });
  else if (cmd === "reopen_tab") invoke("reopen_closed_tab");
  else if (cmd === "close_tab") activeTab() && invoke("close_tab", { id: snap.active });
  else if (cmd === "focus_url") ($("#start").classList.contains("show") ? $("#starturl") : $("#url")).focus();
  else if (cmd === "reload") $("#btn-reload").click();
  else if (cmd === "back") $("#btn-back").click();
  else if (cmd === "forward") $("#btn-fwd").click();
  else if (cmd === "bookmark") $("#btn-star").click();
  else if (cmd === "mute") activeTab() && activeTab().url && invoke("toggle_mute", { id: snap.active });
  else if (cmd === "sidebar") toggleSide();
  else if (cmd === "history") openSettings("history");
  else if (cmd === "downloads") ($("#downloads").classList.contains("hidden") ? openDownloads() : closeDownloads());
  else if (cmd === "next_tab" && n > 1) invoke("activate_tab", { id: snap.tabs[(idx + 1) % n].id });
  else if (cmd === "prev_tab" && n > 1) invoke("activate_tab", { id: snap.tabs[(idx - 1 + n) % n].id });
  else if (cmd.startsWith("tab_") && n) {
    const k = Number(cmd.slice(4));
    const target = k === 9 ? snap.tabs[n - 1] : snap.tabs[k - 1];
    if (target) invoke("activate_tab", { id: target.id });
  }
}
listen("shortcut", (e) => runShortcut(e.payload));

document.addEventListener("keydown", (e) => {
  const k = e.key.toLowerCase();
  if (e.ctrlKey && e.shiftKey && k === "t") { e.preventDefault(); runShortcut("reopen_tab"); }
  else if (e.ctrlKey && !e.shiftKey && k === "t") { e.preventDefault(); runShortcut("new_tab"); }
  else if ((e.ctrlKey && !e.shiftKey && k === "w") || (e.ctrlKey && e.key === "F4")) { e.preventDefault(); runShortcut("close_tab"); }
  else if ((e.ctrlKey && k === "l") || (e.altKey && k === "d") || e.key === "F6") { e.preventDefault(); runShortcut("focus_url"); }
  else if (e.key === "F5" || (e.ctrlKey && k === "r")) { e.preventDefault(); runShortcut("reload"); }
  else if (e.altKey && e.key === "ArrowLeft") { e.preventDefault(); runShortcut("back"); }
  else if (e.altKey && e.key === "ArrowRight") { e.preventDefault(); runShortcut("forward"); }
  else if (e.ctrlKey && k === "h") { e.preventDefault(); runShortcut("history"); }
  else if (e.ctrlKey && k === "j") { e.preventDefault(); runShortcut("downloads"); }
  else if (e.ctrlKey && k === "d") { e.preventDefault(); runShortcut("bookmark"); }
  else if (e.ctrlKey && k === "m") { e.preventDefault(); runShortcut("mute"); }
  else if (e.ctrlKey && k === "b") { e.preventDefault(); runShortcut("sidebar"); }
  else if (e.ctrlKey && e.key === "Tab") { e.preventDefault(); runShortcut(e.shiftKey ? "prev_tab" : "next_tab"); }
  else if (e.ctrlKey && e.key === "PageDown") { e.preventDefault(); runShortcut("next_tab"); }
  else if (e.ctrlKey && e.key === "PageUp") { e.preventDefault(); runShortcut("prev_tab"); }
  else if (e.ctrlKey && /^[1-9]$/.test(e.key)) { e.preventDefault(); runShortcut("tab_" + e.key); }
});

/* ---------- İçerik alanı => Rust (child webview konumu) ---------- */
let rectTimer;
function sendRect() {
  const r = $("#content").getBoundingClientRect();
  invoke("set_content_rect", { x: r.left, y: r.top, w: r.width, h: r.height });
}
new ResizeObserver(() => { cancelAnimationFrame(rectTimer); rectTimer = requestAnimationFrame(sendRect); }).observe($("#content"));

/* ---------- Hızlı erişim ---------- */
function renderQuick() {
  const box = $("#quick");
  box.innerHTML = "";
  QUICK.forEach((q, i) => {
    const b = document.createElement("div");
    b.className = "q"; b.title = q.n + " – " + q.u; b.setAttribute("role", "button");
    b.innerHTML = `<img alt="" src="${esc(iconUrl(q.u))}" /><b>${esc(q.n)}</b><i class="del" title="Kaldır">✕</i>`;
    b.querySelector("b").style.fontWeight = "normal";
    b.querySelector("img").onerror = (e) => e.target.replaceWith(Object.assign(document.createElement("span"), { textContent: (q.n[0] || "?").toUpperCase() }));
    b.onclick = (e) => {
      if (b.classList.contains("confirming")) {
        e.stopPropagation();
        if (e.target.classList.contains("yes")) { QUICK.splice(i, 1); saveQuick(); }
        renderQuick();
        return;
      }
      if (e.target.classList.contains("del")) {
        b.classList.add("confirming");
        b.innerHTML = `<b>Silinsin mi?</b><div class="yn"><u class="yes">Evet</u><u class="no">Hayır</u></div>`;
        return;
      }
      openUrl(q.u, q.keep);
    };
    box.appendChild(b);
  });
  const add = document.createElement("div");
  add.className = "q add"; add.title = "Site ekle"; add.innerHTML = "<span>＋</span>";
  add.onclick = () => { $("#addform").classList.toggle("hidden"); if (sidebar.classList.contains("collapsed")) setCollapsed(false); $("#addurl").focus(); };
  box.appendChild(add);
}
$("#addform").onsubmit = (e) => {
  e.preventDefault();
  const raw = $("#addurl").value.trim();
  if (!/\./.test(raw)) return; // yalnızca site adresi
  const u = resolveInput(raw);
  if (u.includes("google.com/search?q=") && !/google\.com/i.test(raw)) return;
  const h = host(u).replace(/^www\./, "");
  QUICK.push({ n: h.split(".")[0].replace(/^./, (c) => c.toUpperCase()), u });
  saveQuick(); renderQuick();
  $("#addurl").value = ""; $("#addform").classList.add("hidden");
};
renderQuick();

/* ---------- Not defteri (localStorage, debounce) ---------- */
const notes = $("#notes");
notes.value = localStorage.getItem("gcb.notes") || "";
let nt;
notes.oninput = () => {
  $("#note-state").textContent = "…";
  clearTimeout(nt);
  nt = setTimeout(() => { localStorage.setItem("gcb.notes", notes.value); $("#note-state").textContent = "✓ kaydedildi"; setTimeout(() => ($("#note-state").textContent = ""), 1500); }, 400);
};

/* ---------- Yer imleri ---------- */
let bookmarks = JSON.parse(localStorage.getItem("gcb.bookmarks") || "[]");
const saveBm = () => localStorage.setItem("gcb.bookmarks", JSON.stringify(bookmarks));
function renderStar() {
  const a = activeTab();
  const on = a && bookmarks.some((b) => b.url === a.url);
  $("#btn-star").textContent = on ? "★" : "☆";
  $("#btn-star").style.color = on ? "#ffd24a" : "";
  $("#btn-star").disabled = !a || !a.url;
}
function renderBookmarks() {
  const ul = $("#bookmarks");
  ul.innerHTML = bookmarks.length ? "" : '<li class="empty">☆ ile sayfa ekle</li>';
  bookmarks.forEach((b, i) => {
    const li = document.createElement("li");
    li.innerHTML = `<span>🔖</span><span class="t" title="${esc(b.url)}">${esc(b.title || host(b.url))}</span><span class="d" title="Sil">✕</span>`;
    li.onclick = (e) => {
      if (!e.target.classList.contains("d")) return openUrl(b.url);
      if (settings.bmConfirm && !confirm(`"${b.title || host(b.url)}" yer imi silinsin mi?`)) return;
      bookmarks.splice(i, 1); saveBm(); renderBookmarks(); renderStar();
    };
    ul.appendChild(li);
  });
}
$("#btn-star").onclick = () => {
  const a = activeTab();
  if (!a || !a.url) return;
  const i = bookmarks.findIndex((b) => b.url === a.url);
  i >= 0 ? bookmarks.splice(i, 1) : bookmarks.push({ url: a.url, title: a.title });
  saveBm(); renderBookmarks(); renderStar();
};
renderBookmarks();

/* ---------- Canlı istatistikler (görünürken 2 sn'de bir) ---------- */
const adb = $("#adblock");
async function pollStats() {
  if (document.hidden) return;
  try {
    const s = await invoke("get_stats");
    $("#ram").textContent = `RAM: ${s.ram_mb.toFixed(1)} MB` + (settings.showCpu ? ` · CPU ${s.cpu_percent.toFixed(1)}%` : "");
    $("#ram").title = `Toplam ${s.processes} süreç (uygulama + WebView2)`;
    adb.textContent = `🛡 EasyList: ${s.blocked}`;
    adb.className = "badge " + (s.adblock ? "on" : "off");
    adb.title = s.adblock ? `Aktif – ${s.blocked} istek engellendi (tıkla: kapat)` : "Kapalı (tıkla: aç)";
  } catch {}
}
adb.onclick = async () => { await invoke("set_adblock", { enabled: !adb.classList.contains("on") }); pollStats(); };
let pollTimer = setInterval(pollStats, settings.poll);
document.addEventListener("visibilitychange", pollStats);

/* ---------- Ayarlar menüsü (sekmeli) ---------- */
const panel = $("#settings");
const msg = (t) => { $("#set-msg").textContent = t; setTimeout(() => ($("#set-msg").textContent = ""), 3000); };
const THEMES = { neon: ["#3ad0ff", "#9b6bff"], toxic: ["#3dffa8", "#2ab6ff"], ember: ["#ff7a5c", "#ff3d81"], gold: ["#ffd24a", "#ff8a3d"] };

function applyLook() {
  const [a, b] = THEMES[settings.theme] || THEMES.neon;
  const r = document.documentElement.style;
  r.setProperty("--blue", a); r.setProperty("--purple", b); r.setProperty("--tabw", settings.tabw + "px");
  document.body.classList.toggle("noblur", !settings.blur);
  document.querySelectorAll("#themes button").forEach((x) => x.classList.toggle("on", x.dataset.t === settings.theme));
}

function showPane(name) {
  document.querySelectorAll(".snav button").forEach((b) => b.classList.toggle("on", b.dataset.pane === name));
  document.querySelectorAll(".sbody section").forEach((s) => s.classList.toggle("hidden", s.dataset.pane !== name));
  if (name === "history") renderHistory();
  if (name === "perf") renderPerf();
}
document.querySelectorAll(".snav button").forEach((b) => (b.onclick = () => showPane(b.dataset.pane)));

async function openSettings(pane = "general") {
  $("#set-search").value = settings.search;
  $("#set-discard").value = String(settings.discardMin);
  $("#set-suspend").checked = !!settings.instantSuspend;
  $("#set-poll").value = String(settings.poll);
  $("#set-adblock").checked = adb.classList.contains("on");
  $("#set-sidestart").checked = settings.sideStart;
  $("#set-quickkeep").checked = settings.quickKeep;
  $("#set-bmconfirm").checked = settings.bmConfirm;
  $("#set-blur").checked = settings.blur;
  $("#set-tabw").value = String(settings.tabw);
  $("#set-showcpu").checked = settings.showCpu;
  $("#set-histon").checked = settings.histOn;
  $("#ext-doh").checked = await invoke("get_doh").catch(() => false);
  $("#ext-tor-on").checked = !!settings.torOn;
  $("#ext-vpn-on").checked = !!settings.vpnOn;
  $("#ext-proxy-url").value = settings.proxyUrl || "";
  updateVpnUi();
  showPane(pane);
  applyLook();
  updateStartPlaceholder();
  $("#downloads").classList.add("hidden");
  await invoke("set_webviews_visible", { visible: false }); // site katmanları menünün üstünde kalmasın
  panel.classList.remove("hidden");
}
async function closeSettings() {
  panel.classList.add("hidden");
  await invoke("set_webviews_visible", { visible: true });
}
$("#btn-settings").onclick = () => (panel.classList.contains("hidden") ? openSettings() : closeSettings());
$("#set-close").onclick = closeSettings;
panel.onclick = (e) => { if (e.target === panel) closeSettings(); };
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && !panel.classList.contains("hidden")) closeSettings(); });

const bind = (sel, key, conv = (v) => v, after) => {
  const el = $(sel);
  el.onchange = async () => {
    settings[key] = conv(el.type === "checkbox" ? el.checked : el.value);
    saveSettings();
    if (after) await after();
  };
};
bind("#set-search", "search", (v) => v, updateStartPlaceholder);
bind("#set-discard", "discardMin", Number, () => invoke("set_discard_minutes", { minutes: settings.discardMin }));
bind("#set-suspend", "instantSuspend", Boolean, () => invoke("set_instant_suspend", { enabled: !!settings.instantSuspend }));
bind("#set-poll", "poll", Number, () => { clearInterval(pollTimer); pollTimer = setInterval(pollStats, settings.poll); });
bind("#set-sidestart", "sideStart");
bind("#set-quickkeep", "quickKeep");
bind("#set-bmconfirm", "bmConfirm");
bind("#set-blur", "blur", Boolean, applyLook);
bind("#set-tabw", "tabw", Number, applyLook);
bind("#set-showcpu", "showCpu", Boolean, pollStats);
bind("#set-histon", "histOn");
$("#set-adblock").onchange = async (e) => { await invoke("set_adblock", { enabled: e.target.checked }); localStorage.setItem("gcb.adblock", e.target.checked ? "1" : "0"); pollStats(); };
document.querySelectorAll("#themes button").forEach((b) => (b.onclick = () => { settings.theme = b.dataset.t; saveSettings(); applyLook(); }));

$("#set-clear").onclick = async () => {
  if (!confirm("Tüm çerezler ve site verileri silinsin mi? Açık oturumlar kapanacak.")) return;
  try { msg((await invoke("clear_browsing_data")) ? "✓ Temizlendi" : "Önce bir site açın (profil yüklü değil)"); } catch (e) { msg("Hata: " + e); }
};
$("#set-quick").onclick = () => {
  if (!confirm("Hızlı erişim varsayılana döndürülsün mü?")) return;
  QUICK = DEFAULT_QUICK.map((q) => ({ ...q })); saveQuick(); renderQuick(); msg("✓ Sıfırlandı");
};
$("#set-notes").onclick = () => {
  if (!confirm("Tüm notlar silinsin mi?")) return;
  notes.value = ""; localStorage.setItem("gcb.notes", ""); msg("✓ Notlar silindi");
};
$("#set-sleepall").onclick = async () => {
  const targets = snap.tabs.filter((t) => !t.active && !t.sleeping && t.url);
  for (const t of targets) await invoke("discard_tab", { id: t.id });
  msg(`✓ ${targets.length} sekme uyutuldu`); renderPerf();
};
async function renderPerf() {
  const sl = snap.tabs.filter((t) => t.sleeping).length;
  const kept = snap.tabs.filter((t) => t.keep_awake).length;
  $("#perf-live").innerHTML = `Toplam <b>${snap.tabs.length}</b> sekme · <b>${sl}</b> uyuyor · <b>${kept}</b> sekme uyutmadan muaf (🔒)`;
}

/* ---------- Geçmiş ---------- */
let history = JSON.parse(localStorage.getItem("gcb.history") || "[]"); // {u,t,ts}
const saveHist = () => localStorage.setItem("gcb.history", JSON.stringify(history.slice(0, 1000)));
const lastUrl = new Map(); // tabId -> son kaydedilen url
function trackHistory() {
  if (!settings.histOn) return;
  let changed = false;
  for (const t of snap.tabs) {
    if (!t.url) continue;
    if (lastUrl.get(t.id) !== t.url) {
      lastUrl.set(t.id, t.url);
      if (history[0] && history[0].u === t.url) { history[0].ts = Date.now(); }
      else history.unshift({ u: t.url, t: t.title || host(t.url), ts: Date.now() });
      changed = true;
    } else if (history[0] && history[0].u === t.url && t.title && history[0].t !== t.title) {
      history[0].t = t.title; changed = true; // başlık sonradan gelir
    }
  }
  for (const id of [...lastUrl.keys()]) if (!snap.tabs.some((t) => t.id === id)) lastUrl.delete(id);
  if (changed) { saveHist(); if (!panel.classList.contains("hidden") && !$('[data-pane="history"]').classList.contains("hidden")) renderHistory(); }
}
function dayLabel(ts) {
  const d = new Date(ts), n = new Date(), y = new Date(Date.now() - 864e5);
  if (d.toDateString() === n.toDateString()) return "Bugün";
  if (d.toDateString() === y.toDateString()) return "Dün";
  return d.toLocaleDateString("tr-TR", { day: "numeric", month: "long", year: "numeric" });
}
function renderHistory() {
  const q = $("#hist-q").value.trim().toLowerCase();
  const box = $("#hist-list");
  const items = history.map((h, i) => ({ ...h, i })).filter((h) => !q || h.t.toLowerCase().includes(q) || h.u.toLowerCase().includes(q)).slice(0, 300);
  if (!items.length) { box.innerHTML = `<div class="empty-h">${history.length ? "Eşleşme yok" : "Geçmiş boş"}</div>`; return; }
  box.innerHTML = "";
  let day = "";
  for (const h of items) {
    const dl = dayLabel(h.ts);
    if (dl !== day) { day = dl; box.insertAdjacentHTML("beforeend", `<div class="day">${esc(dl)}</div>`); }
    const el = document.createElement("div");
    el.className = "it"; el.title = h.u;
    const time = new Date(h.ts).toLocaleTimeString("tr-TR", { hour: "2-digit", minute: "2-digit" });
    el.innerHTML = `<span class="tm">${time}</span><img alt="" src="${esc(iconUrl(h.u))}" /><span class="tt">${esc(h.t)}<small>${esc(host(h.u))}</small></span><span class="rm" title="Sil">✕</span>`;
    el.querySelector("img").onerror = (e) => (e.target.style.visibility = "hidden");
    el.onclick = async (e) => {
      if (e.target.classList.contains("rm")) { history.splice(h.i, 1); saveHist(); renderHistory(); return; }
      await closeSettings();
      openUrl(h.u);
    };
    box.appendChild(el);
  }
}
$("#hist-q").oninput = renderHistory;
$("#hist-clear").onclick = () => {
  if (!history.length || !confirm("Tüm geçmiş silinsin mi?")) return;
  history = []; saveHist(); renderHistory();
};

/* ---------- İndirme yöneticisi ---------- */
const dlModal = $("#downloads");
let downloads = [];
function renderDownloads() {
  const busy = downloads.some((d) => d.status === "downloading");
  $("#btn-dl").classList.toggle("busy", busy);
  $("#btn-dl").title = busy ? "İndirme devam ediyor… (Ctrl+J)" : "İndirmeler (Ctrl+J)";
  const box = $("#dl-list");
  if (!downloads.length) { box.innerHTML = '<div class="empty-h">Henüz indirme yok</div>'; return; }
  box.innerHTML = "";
  for (const d of downloads) {
    const el = document.createElement("div");
    el.className = "dl-item";
    const lbl = d.status === "downloading" ? "İndiriliyor…" : d.status === "done" ? "Tamamlandı" : "Başarısız";
    el.innerHTML =
      `<div class="dl-info"><div class="dl-name" title="${esc(d.path)}">${esc(d.filename)}</div>` +
      `<div class="dl-sub ${d.status}">${lbl} · ${esc(host(d.url) || d.url)}</div></div>` +
      (d.status === "done" ? `<button class="btn open">Aç</button><button class="btn reveal">Klasörde göster</button>` : "");
    if (d.status === "done") {
      el.querySelector(".open").onclick = () => invoke("open_download", { path: d.path, reveal: false });
      el.querySelector(".reveal").onclick = () => invoke("open_download", { path: d.path, reveal: true });
    }
    box.appendChild(el);
  }
}
async function openDownloads() {
  panel.classList.add("hidden");
  downloads = await invoke("get_downloads");
  renderDownloads();
  await invoke("set_webviews_visible", { visible: false });
  dlModal.classList.remove("hidden");
}
async function closeDownloads() {
  dlModal.classList.add("hidden");
  await invoke("set_webviews_visible", { visible: true });
}
$("#btn-dl").onclick = () => (dlModal.classList.contains("hidden") ? openDownloads() : closeDownloads());
$("#dl-close").onclick = closeDownloads;
dlModal.onclick = (e) => { if (e.target === dlModal) closeDownloads(); };
$("#dl-clear").onclick = () => invoke("clear_downloads");
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && !dlModal.classList.contains("hidden")) closeDownloads(); });
listen("downloads-changed", (e) => { downloads = e.payload; renderDownloads(); });

/* ---------- Eklentiler: Dahili Tor VPN & Güvenli DNS ---------- */
function updateVpnUi() {
  const torOn = !!settings.torOn;
  const proxyOn = !!(settings.vpnOn && settings.proxyUrl);
  const active = torOn || proxyOn;
  $("#vpn-badge").classList.toggle("hidden", !active);
  $("#vpn-badge").textContent = torOn ? "🧅 Tor VPN" : "🌐 Proxy";
  $("#ext-vpn-badge").textContent = torOn ? "Tor Aktif" : proxyOn ? "Proxy Aktif" : "Kapalı";
  $("#ext-vpn-badge").className = "badge " + (active ? "on" : "off");
}
$("#vpn-badge").onclick = () => openSettings("extensions");
$("#ext-tor-on").onchange = async (e) => {
  const on = e.target.checked;
  $("#ext-tor-on").disabled = true;
  if (on) {
    settings.vpnOn = false; saveSettings(); $("#ext-vpn-on").checked = false;
    msg("🧅 Tor ağına bağlanılıyor (ilk sefer ~10-20 sn)…");
  }
  try {
    await invoke("set_tor_vpn", { enabled: on });
    settings.torOn = on; saveSettings();
    updateVpnUi();
    msg(on ? "✓ Dahili Tor VPN aktif!" : "✓ Tor VPN kapatıldı");
  } catch (err) {
    $("#ext-tor-on").checked = false; settings.torOn = false; saveSettings(); updateVpnUi();
    msg("Tor hatası: " + err);
  } finally {
    $("#ext-tor-on").disabled = false;
  }
};
$("#ext-doh").onchange = async (e) => {
  await invoke("set_doh", { enabled: e.target.checked });
  if (confirm((e.target.checked ? "Güvenli DNS (1.1.1.1) açıldı." : "Güvenli DNS kapatıldı.") + " Etkinleşmesi için uygulama şimdi yeniden başlatılsın mı?")) {
    await invoke("restart_app");
  }
};
async function applyProxy() {
  let url = ($("#ext-proxy-url").value || "").trim();
  const on = $("#ext-vpn-on").checked;
  if (on && !url) {
    const found = await invoke("detect_local_proxy").catch(() => null);
    if (found) {
      url = found;
      $("#ext-proxy-url").value = found;
    } else {
      $("#ext-vpn-on").checked = false;
      msg("Yerel VPN/Proxy tüneli bulunamadı. Bir proxy adresi yazın veya 1.1.1.1 Güvenli DNS'i açın.");
      return;
    }
  }
  try {
    await invoke("set_proxy", { url: on ? url : null });
    settings.torOn = false; $("#ext-tor-on").checked = false;
    settings.vpnOn = on; settings.proxyUrl = url; saveSettings();
    updateVpnUi();
    msg(on ? "✓ VPN / Proxy aktif edildi" : "✓ VPN / Proxy kapatıldı");
  } catch (e) {
    $("#ext-vpn-on").checked = false; settings.vpnOn = false; saveSettings(); updateVpnUi();
    msg("Hata: " + e);
  }
}
$("#ext-vpn-on").onchange = applyProxy;
$("#ext-proxy-save").onclick = () => { $("#ext-vpn-on").checked = true; applyProxy(); };

/* ---------- Güncelleme kontrolü ---------- */
async function checkUpdate(silent = false) {
  const st = $("#upd-status"), btn = $("#upd-check"), inst = $("#upd-install");
  if (!silent) { st.textContent = "Kontrol ediliyor…"; btn.disabled = true; }
  try {
    const u = await invoke("check_update");
    if (u) {
      st.textContent = `Yeni sürüm hazır: v${u.version}`;
      inst.classList.remove("hidden");
      $("#btn-settings").classList.add("has-upd");
    } else if (!silent) {
      st.textContent = "✓ Güncelsiniz (v1.0.6)";
      inst.classList.add("hidden");
    }
  } catch (e) {
    if (!silent) st.textContent = "Kontrol edilemedi (repo ayarlı değil veya çevrimdışı)";
  } finally {
    btn.disabled = false;
  }
}
$("#upd-check").onclick = () => checkUpdate(false);
$("#upd-install").onclick = async () => {
  $("#upd-status").textContent = "İndiriliyor ve kuruluyor…";
  $("#upd-install").disabled = true;
  try { await invoke("install_update"); } catch (e) { $("#upd-status").textContent = "Hata: " + e; $("#upd-install").disabled = false; }
};

/* ---------- Pencere düğmeleri ---------- */
const appWin = window.__TAURI__.window.getCurrentWindow();
$("#w-min").onclick = () => appWin.minimize();
$("#w-max").onclick = () => appWin.toggleMaximize();
$("#w-close").onclick = () => appWin.close();

/* ---------- Başlangıç ---------- */
(async () => {
  applyLook();
  updateStartPlaceholder();
  await invoke("set_discard_minutes", { minutes: settings.discardMin });
  await invoke("set_instant_suspend", { enabled: !!settings.instantSuspend });
  if (settings.torOn) invoke("set_tor_vpn", { enabled: true }).catch(() => { settings.torOn = false; saveSettings(); updateVpnUi(); });
  else if (settings.vpnOn && settings.proxyUrl) await invoke("set_proxy", { url: settings.proxyUrl }).catch(() => {});
  updateVpnUi();
  if (localStorage.getItem("gcb.adblock") === "0") await invoke("set_adblock", { enabled: false });
  sendRect();
  snap = await invoke("get_tabs");
  if (!snap.tabs.length) await invoke("new_tab", { url: null });
  else {
    render();
    if (snap.active != null) await invoke("activate_tab", { id: snap.active });
  }
  downloads = await invoke("get_downloads");
  renderDownloads();
  pollStats();
  setTimeout(() => checkUpdate(true), 4000);
})();
