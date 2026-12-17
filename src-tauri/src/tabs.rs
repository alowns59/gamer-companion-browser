//! Sekme yönetimi: child-webview yaşam döngüsü, sekme uyutma (discard), aktivasyon.

use crate::adblock::{self, AdBlock};
use crate::metrics::Metrics;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::webview::{DownloadEvent, NewWindowResponse, WebviewBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, WebviewUrl,
};

pub const DISCARD_AFTER: Duration = Duration::from_secs(5 * 60);
const UI_LABEL: &str = "main";
/// Google/YouTube'un "Chrome'a geç / Chrome'u indir" uyarısı göstermemesi için standart Chrome UA.
const CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

/// Harici sitelere enjekte edilir: kozmetik reklam gizleme + Tauri köprüsünü silme.
const INIT_JS: &str = r#"
(() => {
  try { delete window.__TAURI__; delete window.__TAURI_INTERNALS__; delete window.__TAURI_IPC__; } catch (_) {}
  const css = 'ins.adsbygoogle,[id^="google_ads"],[id*="div-gpt-ad"],[class*="ad-slot"],[class*="adslot"],[class*="ad-banner"],[class*="advert"],[id*="-ad-container"],iframe[src*="doubleclick"],iframe[src*="googlesyndication"],.fandom-sticky-header-ad,.top-ads-container,.bottom-ads-container{display:none!important}';
  const inject = () => { const s = document.createElement('style'); s.textContent = css; (document.head || document.documentElement).appendChild(s); };
  if (document.documentElement) inject(); else document.addEventListener('DOMContentLoaded', inject, { once: true });
})();
"#;

#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub struct Tab {
    pub id: u32,
    pub url: String,
    pub title: String,
    pub last_active: Instant,
    /// true => otomatik uyutmadan muaf (müzik, Discord vb.)
    pub keep_awake: bool,
    /// Sekme sesi kapatılmış mı
    pub muted: bool,
    /// Yeni sekme sayfasına geri dönüldüğünde İleri tuşuyla dönülecek URL
    pub home_forward: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct DownloadItem {
    pub id: u32,
    pub filename: String,
    pub url: String,
    pub path: String,
    /// "downloading" | "done" | "failed"
    pub status: String,
}

#[derive(Default)]
pub struct Inner {
    pub tabs: Vec<Tab>,
    pub active: Option<u32>,
    pub next_id: u32,
    pub rect: Rect,
    pub closed_tabs: Vec<String>,
    pub downloads: Vec<DownloadItem>,
    pub next_dl_id: u32,
}

pub struct AppState {
    pub inner: Mutex<Inner>,
    /// Otomatik uyutma süresi (sn). 0 => kapalı.
    pub discard_secs: AtomicU64,
    /// Arka plan sekmelerini anında dondurma (varsayılan: kapalı).
    pub instant_suspend: AtomicBool,
    /// Aktif VPN / Proxy adresi (http:// veya socks5://).
    pub proxy_url: Mutex<Option<Url>>,
    pub adblock: Arc<AdBlock>,
    pub metrics: Mutex<Metrics>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner { next_id: 1, next_dl_id: 1, ..Default::default() }),
            discard_secs: AtomicU64::new(DISCARD_AFTER.as_secs()),
            instant_suspend: AtomicBool::new(false),
            proxy_url: Mutex::new(None),
            adblock: AdBlock::new(),
            metrics: Mutex::new(Metrics::new()),
        }
    }
}

#[derive(Serialize, Clone)]
pub struct TabInfo {
    pub id: u32,
    pub url: String,
    pub title: String,
    pub active: bool,
    /// Webview bellekten silinmiş (url dolu ama webview yok)
    pub sleeping: bool,
    pub keep_awake: bool,
    pub muted: bool,
    pub can_forward: bool,
}

#[derive(Serialize, Clone)]
pub struct Snapshot {
    pub tabs: Vec<TabInfo>,
    pub active: Option<u32>,
}

pub fn label(id: u32) -> String {
    format!("tab-{id}")
}

fn parse_http(url: &str) -> Result<Url, String> {
    let u: Url = url.parse().map_err(|e| format!("Geçersiz URL: {e}"))?;
    match u.scheme() {
        "http" | "https" => Ok(u),
        s => Err(format!("İzin verilmeyen protokol: {s}")),
    }
}

pub fn snapshot(app: &AppHandle) -> Snapshot {
    let st = app.state::<AppState>();
    let g = st.inner.lock().unwrap();
    let tabs = g
        .tabs
        .iter()
        .map(|t| TabInfo {
            id: t.id,
            url: t.url.clone(),
            title: t.title.clone(),
            active: g.active == Some(t.id),
            sleeping: !t.url.is_empty() && app.get_webview(&label(t.id)).is_none(),
            keep_awake: t.keep_awake,
            muted: t.muted,
            can_forward: t.home_forward.is_some(),
        })
        .collect();
    Snapshot { tabs, active: g.active }
}

#[derive(Serialize, Deserialize)]
struct SavedTab {
    url: String,
    title: String,
    keep_awake: bool,
    muted: bool,
}

#[derive(Serialize, Deserialize)]
struct SavedSession {
    tabs: Vec<SavedTab>,
    active_idx: Option<usize>,
}

fn session_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_local_data_dir().ok().map(|d| d.join("session.json"))
}

pub fn save_session(app: &AppHandle) {
    let Some(path) = session_path(app) else { return };
    let st = app.state::<AppState>();
    let g = st.inner.lock().unwrap();
    let active_idx = g.active.and_then(|a| g.tabs.iter().position(|t| t.id == a));
    let tabs = g
        .tabs
        .iter()
        .map(|t| SavedTab {
            url: t.url.clone(),
            title: t.title.clone(),
            keep_awake: t.keep_awake,
            muted: t.muted,
        })
        .collect();
    drop(g);
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if let Ok(json) = serde_json::to_string(&SavedSession { tabs, active_idx }) {
        let _ = std::fs::write(path, json);
    }
}

pub fn restore_session(app: &AppHandle) {
    let Some(path) = session_path(app) else { return };
    let Ok(raw) = std::fs::read_to_string(path) else { return };
    let Ok(s) = serde_json::from_str::<SavedSession>(&raw) else { return };
    if s.tabs.is_empty() {
        return;
    }
    let st = app.state::<AppState>();
    let mut g = st.inner.lock().unwrap();
    let now = Instant::now();
    for st_tab in s.tabs {
        if !st_tab.url.is_empty() && parse_http(&st_tab.url).is_err() {
            continue;
        }
        let id = g.next_id;
        g.next_id += 1;
        g.tabs.push(Tab {
            id,
            url: st_tab.url,
            title: st_tab.title,
            last_active: now,
            keep_awake: st_tab.keep_awake,
            muted: st_tab.muted,
            home_forward: None,
        });
    }
    g.active = s
        .active_idx
        .and_then(|i| g.tabs.get(i))
        .or_else(|| g.tabs.first())
        .map(|t| t.id);
}

pub fn emit(app: &AppHandle) {
    let _ = app.emit_to(UI_LABEL, "tabs-changed", snapshot(app));
    save_session(app);
}

pub fn emit_downloads(app: &AppHandle) {
    let st = app.state::<AppState>();
    let list = st.inner.lock().unwrap().downloads.clone();
    let _ = app.emit_to(UI_LABEL, "downloads-changed", list);
}

#[cfg(windows)]
fn apply_mute<R: tauri::Runtime>(webview: &tauri::Webview<R>, muted: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows::core::Interface;
    let _ = webview.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else { return };
        let Ok(core8) = core.cast::<ICoreWebView2_8>() else { return };
        let _ = core8.SetIsMuted(muted);
    });
}
#[cfg(not(windows))]
fn apply_mute<R: tauri::Runtime>(_: &tauri::Webview<R>, _: bool) {}

/// Chrome kısayolları + SPA (YouTube vb.) URL değişimi takibi.
#[cfg(windows)]
fn install_hooks<R: tauri::Runtime>(webview: &tauri::Webview<R>, app: AppHandle, id: u32) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    };
    use webview2_com::{
        take_pwstr, AcceleratorKeyPressedEventHandler, HistoryChangedEventHandler,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
    };

    let app_hist = app.clone();
    let _ = webview.with_webview(move |wv| unsafe {
        let ctrl = wv.controller();
        if let Ok(core) = ctrl.CoreWebView2() {
            let mut htoken = Default::default();
            let h_handler = HistoryChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(core) = sender {
                    let mut uri = windows::core::PWSTR::null();
                    if core.Source(&mut uri).is_ok() {
                        let u = take_pwstr(uri);
                        if u.starts_with("http://") || u.starts_with("https://") {
                            update_tab(&app_hist, id, Some(u), None);
                        }
                    }
                }
                Ok(())
            }));
            let _ = core.add_HistoryChanged(&h_handler, &mut htoken);
        }
        let mut token = Default::default();
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
            args.KeyEventKind(&mut kind)?;
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }
            let mut vk = 0u32;
            args.VirtualKey(&mut vk)?;
            let is_ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let is_shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let is_alt = GetKeyState(VK_MENU.0 as i32) < 0;

            let cmd: Option<&str> = match (is_ctrl, is_shift, is_alt, vk) {
                (true, false, false, 0x54) => Some("new_tab"),       // Ctrl+T
                (true, true, false, 0x54) => Some("reopen_tab"),     // Ctrl+Shift+T
                (true, false, false, 0x57) => Some("close_tab"),     // Ctrl+W
                (true, false, false, 0x73) => Some("close_tab"),     // Ctrl+F4
                (true, false, false, 0x4C) => Some("focus_url"),     // Ctrl+L
                (false, false, true, 0x44) => Some("focus_url"),     // Alt+D
                (false, false, false, 0x75) => Some("focus_url"),    // F6
                (true, false, false, 0x48) => Some("history"),       // Ctrl+H
                (true, false, false, 0x4A) => Some("downloads"),     // Ctrl+J
                (true, false, false, 0x44) => Some("bookmark"),      // Ctrl+D
                (true, false, false, 0x4D) => Some("mute"),          // Ctrl+M
                (true, false, false, 0x42) | (true, true, false, 0x42) => Some("sidebar"), // Ctrl+B / Ctrl+Shift+B
                (true, false, false, 0x09) | (true, false, false, 0x22) => Some("next_tab"), // Ctrl+Tab / Ctrl+PgDn
                (true, true, false, 0x09) | (true, false, false, 0x21) => Some("prev_tab"),  // Ctrl+Shift+Tab / Ctrl+PgUp
                (true, false, false, 0x52) | (true, true, false, 0x52) => Some("reload"),     // Ctrl+R / Ctrl+Shift+R
                (true, false, false, 0x31..=0x39) => match vk {
                    0x31 => Some("tab_1"), 0x32 => Some("tab_2"), 0x33 => Some("tab_3"),
                    0x34 => Some("tab_4"), 0x35 => Some("tab_5"), 0x36 => Some("tab_6"),
                    0x37 => Some("tab_7"), 0x38 => Some("tab_8"), _ => Some("tab_9"),
                },
                _ => None,
            };
            if let Some(c) = cmd {
                let _ = args.SetHandled(true);
                let _ = app.emit_to(UI_LABEL, "shortcut", c);
            }
            Ok(())
        }));
        let _ = ctrl.add_AcceleratorKeyPressed(&handler, &mut token);
    });
}
#[cfg(not(windows))]
fn install_hooks<R: tauri::Runtime>(_: &tauri::Webview<R>, _: AppHandle, _: u32) {}

#[cfg(windows)]
fn set_suspended<R: tauri::Runtime>(webview: &tauri::Webview<R>, suspend: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, ICoreWebView2_3, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use webview2_com::TrySuspendCompletedHandler;
    use windows::core::Interface;
    let _ = webview.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else { return };
        if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
            let level = if suspend {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            let _ = core19.SetMemoryUsageTargetLevel(level);
        }
        let Ok(core3) = core.cast::<ICoreWebView2_3>() else { return };
        if suspend {
            let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = core3.TrySuspend(&handler);
        } else {
            let _ = core3.Resume();
        }
    });
}
#[cfg(not(windows))]
fn set_suspended<R: tauri::Runtime>(_: &tauri::Webview<R>, _: bool) {}

fn update_tab(app: &AppHandle, id: u32, url: Option<String>, title: Option<String>) {
    let st = app.state::<AppState>();
    {
        let mut g = st.inner.lock().unwrap();
        if let Some(t) = g.tabs.iter_mut().find(|t| t.id == id) {
            if let Some(u) = url {
                t.url = u;
            }
            if let Some(ti) = title {
                t.title = ti;
            }
        } else {
            return;
        }
    }
    emit(app);
}

/// Child webview'ı oluşturur (kilit TUTMADAN çağrılmalı).
fn build_webview(app: &AppHandle, id: u32, url: &str) -> Result<(), String> {
    let st = app.state::<AppState>();
    let parsed = parse_http(url)?;
    let rect = st.inner.lock().unwrap().rect;
    let window = app.get_window(UI_LABEL).ok_or("Ana pencere bulunamadı")?;
    let profile = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("browsing-profile"); // UI profilinden AYRI çerez/oturum deposu

    let (a_nav, a_title, a_load, a_win, a_dl) =
        (app.clone(), app.clone(), app.clone(), app.clone(), app.clone());
    let muted = st.inner.lock().unwrap().tabs.iter().find(|t| t.id == id).map_or(false, |t| t.muted);
    let proxy = st.proxy_url.lock().unwrap().clone();
    let mut builder = WebviewBuilder::new(label(id), WebviewUrl::External(parsed))
        .user_agent(CHROME_UA)
        .data_directory(profile)
        .initialization_script(INIT_JS);
    if let Some(p) = proxy {
        builder = builder.proxy_url(p);
    }
    let builder = builder
        .on_navigation(move |u| {
            if !matches!(u.scheme(), "http" | "https") {
                return false; // file:, javascript:, tauri: vb. engellenir
            }
            update_tab(&a_nav, id, Some(u.to_string()), None);
            true
        })
        .on_document_title_changed(move |_, title| {
            update_tab(&a_title, id, None, Some(title));
        })
        .on_page_load(move |wv, payload| {
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
                update_tab(&a_load, id, Some(payload.url().to_string()), None);
                let _ = wv;
            }
        })
        .on_new_window(move |u, features| {
            let s = u.as_str();
            let is_popup = features.size().is_some()
                || s.contains("accounts.google.com")
                || s.contains("/oauth")
                || s.contains("appleid.apple.com")
                || s.contains("facebook.com/v")
                || s.contains("login.live.com");
            if is_popup && matches!(u.scheme(), "http" | "https") {
                // OAuth / giriş pencereleri window.opener bağlantısına ihtiyaç duyar => yerel popup olarak izin ver
                return NewWindowResponse::Allow;
            }
            // Normal target=_blank bağlantılar => yeni sekme olarak aç
            if matches!(u.scheme(), "http" | "https") {
                let app = a_win.clone();
                let url = u.to_string();
                tauri::async_runtime::spawn(async move {
                    let _ = new_tab(&app, Some(url));
                });
            }
            NewWindowResponse::Deny
        })
        .on_download(move |_, event| {
            let st = a_dl.state::<AppState>();
            match event {
                DownloadEvent::Requested { url, destination } => {
                    let filename = destination
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("dosya")
                        .to_string();
                    let path = destination.to_string_lossy().to_string();
                    let mut g = st.inner.lock().unwrap();
                    let dl_id = g.next_dl_id;
                    g.next_dl_id += 1;
                    g.downloads.insert(
                        0,
                        DownloadItem {
                            id: dl_id,
                            filename,
                            url: url.to_string(),
                            path,
                            status: "downloading".into(),
                        },
                    );
                    g.downloads.truncate(50);
                    drop(g);
                    emit_downloads(&a_dl);
                    true
                }
                DownloadEvent::Finished { url, path, success } => {
                    let mut g = st.inner.lock().unwrap();
                    if let Some(d) = g
                        .downloads
                        .iter_mut()
                        .find(|d| d.url == url.as_str() && d.status == "downloading")
                    {
                        d.status = if success { "done" } else { "failed" }.into();
                        if let Some(p) = path {
                            d.path = p.to_string_lossy().to_string();
                        }
                    }
                    drop(g);
                    emit_downloads(&a_dl);
                    true
                }
                _ => true,
            }
        });

    let wv = window
        .add_child(builder, LogicalPosition::new(rect.x, rect.y), LogicalSize::new(rect.w, rect.h))
        .map_err(|e| e.to_string())?;
    adblock::install(&wv, st.adblock.clone());
    install_hooks(&wv, app.clone(), id);
    if muted {
        apply_mute(&wv, true);
    }
    Ok(())
}

/// Ayarlar gibi arayüz katmanları açıkken sitelerin (child webview) üstte kalmaması için.
pub fn set_visible(app: &AppHandle, visible: bool) {
    let st = app.state::<AppState>();
    let (active, ids) = {
        let g = st.inner.lock().unwrap();
        (g.active, g.tabs.iter().map(|t| t.id).collect::<Vec<_>>())
    };
    for id in ids {
        if let Some(w) = app.get_webview(&label(id)) {
            if !visible || active != Some(id) {
                let _ = w.hide();
            } else {
                let _ = w.show();
            }
        }
    }
    if !visible {
        return;
    }
}

pub fn apply_rect(app: &AppHandle) {
    let st = app.state::<AppState>();
    let (active, r) = {
        let g = st.inner.lock().unwrap();
        (g.active, g.rect)
    };
    if let Some(id) = active {
        if let Some(wv) = app.get_webview(&label(id)) {
            let _ = wv.set_position(LogicalPosition::new(r.x, r.y));
            let _ = wv.set_size(LogicalSize::new(r.w.max(1.0), r.h.max(1.0)));
        }
    }
}

pub fn activate(app: &AppHandle, id: u32) -> Result<(), String> {
    let st = app.state::<AppState>();
    let (url, others) = {
        let mut g = st.inner.lock().unwrap();
        let now = Instant::now();
        let tab = g.tabs.iter_mut().find(|t| t.id == id).ok_or("Sekme yok")?;
        tab.last_active = now;
        let url = tab.url.clone();
        g.active = Some(id);
        (
            url,
            g.tabs
                .iter()
                .filter(|t| t.id != id)
                .map(|t| (t.id, t.keep_awake))
                .collect::<Vec<_>>(),
        )
    };
    let suspend_bg = st.instant_suspend.load(Ordering::Relaxed);
    for (o, keep) in others {
        if let Some(w) = app.get_webview(&label(o)) {
            let _ = w.hide();
            if suspend_bg && !keep {
                set_suspended(&w, true); // opsiyonel: anında dondurma açıksa askıya al
            }
        }
    }
    if !url.is_empty() {
        if app.get_webview(&label(id)).is_none() {
            build_webview(app, id, &url)?; // uyuyan sekme anında yeniden yüklenir
        }
        apply_rect(app);
        if let Some(w) = app.get_webview(&label(id)) {
            set_suspended(&w, false);
            let _ = w.show();
            let _ = w.set_focus();
        }
    }
    emit(app);
    Ok(())
}

pub fn new_tab(app: &AppHandle, url: Option<String>) -> Result<u32, String> {
    let url = url.unwrap_or_default();
    if !url.is_empty() {
        parse_http(&url)?;
    }
    let st = app.state::<AppState>();
    let id = {
        let mut g = st.inner.lock().unwrap();
        let id = g.next_id;
        g.next_id += 1;
        g.tabs.push(Tab {
            id,
            title: if url.is_empty() { "Yeni Sekme".into() } else { url.clone() },
            url,
            last_active: Instant::now(),
            keep_awake: false,
            muted: false,
            home_forward: None,
        });
        id
    };
    activate(app, id)?;
    Ok(id)
}

pub fn close_tab(app: &AppHandle, id: u32) -> Result<(), String> {
    let st = app.state::<AppState>();
    let next = {
        let mut g = st.inner.lock().unwrap();
        let pos = g.tabs.iter().position(|t| t.id == id).ok_or("Sekme yok")?;
        let removed = g.tabs.remove(pos);
        if !removed.url.is_empty() {
            g.closed_tabs.push(removed.url);
            if g.closed_tabs.len() > 20 {
                g.closed_tabs.remove(0);
            }
        }
        if g.active == Some(id) {
            let n = g.tabs.get(pos).or_else(|| pos.checked_sub(1).and_then(|p| g.tabs.get(p))).map(|t| t.id);
            g.active = None;
            Some(n)
        } else {
            None
        }
    };
    if let Some(w) = app.get_webview(&label(id)) {
        let _ = w.close();
    }
    match next {
        Some(Some(n)) => activate(app, n)?,
        Some(None) => {
            new_tab(app, None)?;
        }
        None => emit(app),
    }
    Ok(())
}

/// Sekmeyi uyut: WebView nesnesini bellekten SİL; başlık/ikon/URL kalır.
pub fn discard_tab(app: &AppHandle, id: u32) -> Result<(), String> {
    let st = app.state::<AppState>();
    {
        let g = st.inner.lock().unwrap();
        if g.tabs.iter().find(|t| t.id == id).ok_or("Sekme yok")?.url.is_empty() {
            return Ok(());
        }
    }
    if let Some(w) = app.get_webview(&label(id)) {
        w.close().map_err(|e| e.to_string())?;
    }
    // Aktif sekme uyutulursa bir komşuya geç
    let was_active = st.inner.lock().unwrap().active == Some(id);
    if was_active {
        let other = {
            let g = st.inner.lock().unwrap();
            g.tabs.iter().find(|t| t.id != id).map(|t| t.id)
        };
        if let Some(o) = other {
            activate(app, o)?;
            return Ok(());
        }
        st.inner.lock().unwrap().active = None;
    }
    emit(app);
    Ok(())
}

pub fn navigate(app: &AppHandle, id: u32, url: &str) -> Result<(), String> {
    let parsed = parse_http(url)?;
    let st = app.state::<AppState>();
    {
        let mut g = st.inner.lock().unwrap();
        let t = g.tabs.iter_mut().find(|t| t.id == id).ok_or("Sekme yok")?;
        t.url = parsed.to_string();
        t.title = parsed.host_str().unwrap_or("").to_string();
        t.home_forward = None;
    }
    match app.get_webview(&label(id)) {
        Some(w) => w.navigate(parsed).map_err(|e| e.to_string())?,
        None => build_webview(app, id, parsed.as_str())?,
    }
    activate(app, id)
}

pub fn go_home(app: &AppHandle, id: u32) -> Result<(), String> {
    let st = app.state::<AppState>();
    {
        let mut g = st.inner.lock().unwrap();
        let t = g.tabs.iter_mut().find(|t| t.id == id).ok_or("Sekme yok")?;
        if t.url.is_empty() {
            return Ok(());
        }
        t.home_forward = Some(std::mem::take(&mut t.url));
        t.title = "Yeni Sekme".into();
    }
    if let Some(w) = app.get_webview(&label(id)) {
        let _ = w.close();
    }
    emit(app);
    Ok(())
}

pub fn nav_action(app: &AppHandle, id: u32, action: &str) -> Result<(), String> {
    if action == "forward" {
        let fwd = {
            let st = app.state::<AppState>();
            let mut g = st.inner.lock().unwrap();
            let t = g.tabs.iter_mut().find(|t| t.id == id).ok_or("Sekme yok")?;
            if t.url.is_empty() {
                t.home_forward.take()
            } else {
                None
            }
        };
        if let Some(u) = fwd {
            return navigate(app, id, &u);
        }
    }

    let Some(w) = app.get_webview(&label(id)) else {
        return Ok(());
    };

    #[cfg(windows)]
    {
        let app_c = app.clone();
        let act = action.to_string();
        w.with_webview(move |wv| unsafe {
            use windows::core::BOOL;
            let Ok(core) = wv.controller().CoreWebView2() else { return };
            match act.as_str() {
                "back" => {
                    let mut can = BOOL(0);
                    if core.CanGoBack(&mut can).is_ok() && can.as_bool() {
                        let _ = core.GoBack();
                    } else {
                        tauri::async_runtime::spawn(async move {
                            let _ = go_home(&app_c, id);
                        });
                    }
                }
                "forward" => {
                    let _ = core.GoForward();
                }
                "reload" => {
                    let _ = core.Reload();
                }
                _ => {}
            }
        })
        .map_err(|e| e.to_string())?;
        return Ok(());
    }

    #[cfg(not(windows))]
    {
        let js = match action {
            "back" => "history.back()",
            "forward" => "history.forward()",
            "reload" => "location.reload()",
            _ => return Err("Bilinmeyen eylem".into()),
        };
        w.eval(js).map_err(|e| e.to_string())
    }
}

pub fn toggle_mute(app: &AppHandle, id: u32) -> Result<(), String> {
    let muted = {
        let st = app.state::<AppState>();
        let mut g = st.inner.lock().unwrap();
        let t = g.tabs.iter_mut().find(|t| t.id == id).ok_or("Sekme yok")?;
        t.muted = !t.muted;
        t.muted
    };
    if let Some(w) = app.get_webview(&label(id)) {
        apply_mute(&w, muted);
    }
    emit(app);
    Ok(())
}

pub fn reopen_closed_tab(app: &AppHandle) -> Result<(), String> {
    let url = {
        let st = app.state::<AppState>();
        let mut g = st.inner.lock().unwrap();
        g.closed_tabs.pop()
    };
    if let Some(u) = url {
        new_tab(app, Some(u))?;
    }
    Ok(())
}

pub fn set_proxy(app: &AppHandle, raw: Option<String>) -> Result<(), String> {
    let parsed = match raw.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            let u: Url = s.parse().map_err(|e| format!("Geçersiz proxy adresi: {e}"))?;
            if !matches!(u.scheme(), "http" | "https" | "socks5") {
                return Err("Yalnızca http://, https:// veya socks5:// desteklenir".into());
            }
            Some(u)
        }
        None => None,
    };
    let st = app.state::<AppState>();
    *st.proxy_url.lock().unwrap() = parsed;

    // Açık webview'ları kapat ki yeni proxy ayarıyla yeniden yüklensinler
    let (active, ids) = {
        let g = st.inner.lock().unwrap();
        (g.active, g.tabs.iter().map(|t| t.id).collect::<Vec<_>>())
    };
    for id in ids {
        if let Some(w) = app.get_webview(&label(id)) {
            let _ = w.close();
        }
    }
    if let Some(a) = active {
        let _ = activate(app, a);
    }
    Ok(())
}

pub fn resume_all(app: &AppHandle) {
    let st = app.state::<AppState>();
    let ids: Vec<u32> = st.inner.lock().unwrap().tabs.iter().map(|t| t.id).collect();
    for id in ids {
        if let Some(w) = app.get_webview(&label(id)) {
            set_suspended(&w, false);
        }
    }
}

/// Her 20 sn'de bir: arka planda 5 dk'dan uzun süredir kullanılmayan sekmeleri uyut.
pub fn spawn_auto_discard(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(20));
        let limit = app.state::<AppState>().discard_secs.load(Ordering::Relaxed);
        if limit == 0 {
            continue;
        }
        let limit = Duration::from_secs(limit);
        let victims: Vec<u32> = {
            let st = app.state::<AppState>();
            let g = st.inner.lock().unwrap();
            g.tabs
                .iter()
                .filter(|t| {
                    g.active != Some(t.id)
                        && !t.keep_awake
                        && !t.url.is_empty()
                        && t.last_active.elapsed() >= limit
                })
                .map(|t| t.id)
                .collect()
        };
        for id in victims {
            if app.get_webview(&label(id)).is_some() {
                let _ = discard_tab(&app, id);
            }
        }
    });
}
