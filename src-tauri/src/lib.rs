mod adblock;
mod metrics;
mod tabs;
mod tor;

use std::sync::atomic::Ordering;
use tabs::{AppState, DownloadItem, Rect, Snapshot};
use tauri::{AppHandle, Manager, Webview};

/// Savunma derinliği: capability zaten harici sitelere IPC vermez; ayrıca her komut
/// yalnızca ana arayüz webview'ından (label == "main") çağrılabilir.
fn ensure_ui(webview: &Webview) -> Result<(), String> {
    if webview.label() == "main" {
        Ok(())
    } else {
        Err("Yetkisiz çağrı".into())
    }
}

#[tauri::command]
fn get_tabs(webview: Webview, app: AppHandle) -> Result<Snapshot, String> {
    ensure_ui(&webview)?;
    Ok(tabs::snapshot(&app))
}

#[tauri::command]
async fn new_tab(webview: Webview, app: AppHandle, url: Option<String>) -> Result<u32, String> {
    ensure_ui(&webview)?;
    tabs::new_tab(&app, url)
}

#[tauri::command]
async fn activate_tab(webview: Webview, app: AppHandle, id: u32) -> Result<(), String> {
    ensure_ui(&webview)?;
    tabs::activate(&app, id)
}

#[tauri::command]
async fn close_tab(webview: Webview, app: AppHandle, id: u32) -> Result<(), String> {
    ensure_ui(&webview)?;
    tabs::close_tab(&app, id)
}

#[tauri::command]
async fn discard_tab(webview: Webview, app: AppHandle, id: u32) -> Result<(), String> {
    ensure_ui(&webview)?;
    tabs::discard_tab(&app, id)
}

#[tauri::command]
async fn navigate(webview: Webview, app: AppHandle, id: u32, url: String) -> Result<(), String> {
    ensure_ui(&webview)?;
    tabs::navigate(&app, id, &url)
}

#[tauri::command]
async fn nav_action(webview: Webview, app: AppHandle, id: u32, action: String) -> Result<(), String> {
    ensure_ui(&webview)?;
    if !matches!(action.as_str(), "back" | "forward" | "reload") {
        return Err("Bilinmeyen eylem".into());
    }
    tabs::nav_action(&app, id, &action)
}

#[tauri::command]
fn reorder_tabs(webview: Webview, app: AppHandle, ids: Vec<u32>) -> Result<(), String> {
    ensure_ui(&webview)?;
    {
        let st = app.state::<AppState>();
        let mut g = st.inner.lock().unwrap();
        g.tabs.sort_by_key(|t| ids.iter().position(|i| *i == t.id).unwrap_or(usize::MAX));
    }
    tabs::emit(&app);
    Ok(())
}

#[tauri::command]
fn toggle_keep_awake(webview: Webview, app: AppHandle, id: u32) -> Result<(), String> {
    ensure_ui(&webview)?;
    {
        let st = app.state::<AppState>();
        let mut g = st.inner.lock().unwrap();
        if let Some(t) = g.tabs.iter_mut().find(|t| t.id == id) {
            t.keep_awake = !t.keep_awake;
        }
    }
    tabs::emit(&app);
    Ok(())
}

#[tauri::command]
async fn toggle_mute(webview: Webview, app: AppHandle, id: u32) -> Result<(), String> {
    ensure_ui(&webview)?;
    tabs::toggle_mute(&app, id)
}

#[tauri::command]
async fn reopen_closed_tab(webview: Webview, app: AppHandle) -> Result<(), String> {
    ensure_ui(&webview)?;
    tabs::reopen_closed_tab(&app)
}

#[tauri::command]
fn get_downloads(webview: Webview, app: AppHandle) -> Result<Vec<DownloadItem>, String> {
    ensure_ui(&webview)?;
    Ok(app.state::<AppState>().inner.lock().unwrap().downloads.clone())
}

#[tauri::command]
fn clear_downloads(webview: Webview, app: AppHandle) -> Result<(), String> {
    ensure_ui(&webview)?;
    {
        let st = app.state::<AppState>();
        let mut g = st.inner.lock().unwrap();
        g.downloads.retain(|d| d.status == "downloading");
    }
    tabs::emit_downloads(&app);
    Ok(())
}

#[tauri::command]
fn open_download(webview: Webview, path: String, reveal: bool) -> Result<(), String> {
    ensure_ui(&webview)?;
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("explorer");
        if reveal {
            cmd.arg(format!("/select,{path}"));
        } else {
            cmd.arg(&path);
        }
        cmd.spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        let _ = (path, reveal);
    }
    Ok(())
}

#[tauri::command]
fn set_content_rect(webview: Webview, app: AppHandle, x: f64, y: f64, w: f64, h: f64) -> Result<(), String> {
    ensure_ui(&webview)?;
    app.state::<AppState>().inner.lock().unwrap().rect = Rect { x, y, w, h };
    tabs::apply_rect(&app);
    Ok(())
}

#[tauri::command]
fn set_adblock(webview: Webview, app: AppHandle, enabled: bool) -> Result<(), String> {
    ensure_ui(&webview)?;
    app.state::<AppState>().adblock.enabled.store(enabled, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
fn set_discard_minutes(webview: Webview, app: AppHandle, minutes: u64) -> Result<(), String> {
    ensure_ui(&webview)?;
    app.state::<AppState>().discard_secs.store(minutes.min(24 * 60) * 60, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
fn set_instant_suspend(webview: Webview, app: AppHandle, enabled: bool) -> Result<(), String> {
    ensure_ui(&webview)?;
    app.state::<AppState>().instant_suspend.store(enabled, Ordering::Relaxed);
    if !enabled {
        tabs::resume_all(&app);
    }
    Ok(())
}

#[tauri::command]
async fn set_webviews_visible(webview: Webview, app: AppHandle, visible: bool) -> Result<(), String> {
    ensure_ui(&webview)?;
    tabs::set_visible(&app, visible);
    Ok(())
}

/// Çerez, önbellek ve oturum verisini siler (tarayıcı profili; arayüz verisi etkilenmez).
#[tauri::command]
async fn clear_browsing_data(webview: Webview, app: AppHandle) -> Result<bool, String> {
    ensure_ui(&webview)?;
    let any = app.webviews().into_iter().find(|(l, _)| l.starts_with("tab-")).map(|(_, w)| w);
    match any {
        Some(w) => {
            w.clear_all_browsing_data().map_err(|e| e.to_string())?;
            Ok(true)
        }
        None => Ok(false), // açık sekme yok => profil şu an yüklü değil
    }
}

#[tauri::command]
async fn set_proxy(webview: Webview, app: AppHandle, url: Option<String>) -> Result<(), String> {
    ensure_ui(&webview)?;
    tabs::set_proxy(&app, url)
}

#[tauri::command]
fn set_doh(webview: Webview, app: AppHandle, enabled: bool) -> Result<(), String> {
    ensure_ui(&webview)?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let flag = dir.join("doh.enabled");
    if enabled {
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(flag, "1").map_err(|e| e.to_string())?;
    } else if flag.exists() {
        std::fs::remove_file(flag).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn get_doh(webview: Webview, app: AppHandle) -> Result<bool, String> {
    ensure_ui(&webview)?;
    let flag = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("doh.enabled");
    Ok(flag.exists())
}

#[tauri::command]
fn detect_local_proxy(webview: Webview) -> Result<Option<String>, String> {
    ensure_ui(&webview)?;
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    for (port, scheme) in [(40000, "socks5"), (10808, "socks5"), (1080, "socks5"), (7890, "http")] {
        let addr: SocketAddr = ([127, 0, 0, 1], port).into();
        if TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok() {
            return Ok(Some(format!("{scheme}://127.0.0.1:{port}")));
        }
    }
    Ok(None)
}

#[tauri::command]
async fn set_tor_vpn(
    webview: Webview,
    app: AppHandle,
    tor: tauri::State<'_, tor::TorBridge>,
    enabled: bool,
) -> Result<Option<String>, String> {
    ensure_ui(&webview)?;
    if !enabled {
        tabs::set_proxy(&app, None)?;
        return Ok(None);
    }
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let port = tor.ensure_started(dir).await?;
    let url = format!("socks5://127.0.0.1:{port}");
    tabs::set_proxy(&app, Some(url.clone()))?;
    Ok(Some(url))
}

#[tauri::command]
fn restart_app(webview: Webview, app: AppHandle) -> Result<(), String> {
    ensure_ui(&webview)?;
    app.restart();
}

#[derive(serde::Serialize)]
struct Stats {
    ram_mb: f64,
    cpu_percent: f32,
    processes: usize,
    blocked: u64,
    adblock: bool,
}

/// Uygulamanın (WebView2 süreçleri dahil) anlık RAM/CPU değeri.
#[tauri::command]
fn get_stats(webview: Webview, app: AppHandle) -> Result<Stats, String> {
    ensure_ui(&webview)?;
    let st = app.state::<AppState>();
    let s = st.metrics.lock().unwrap().sample();
    Ok(Stats {
        ram_mb: s.ram_mb,
        cpu_percent: s.cpu_percent,
        processes: s.processes,
        blocked: st.adblock.blocked.load(Ordering::Relaxed),
        adblock: st.adblock.enabled.load(Ordering::Relaxed),
    })
}

#[derive(serde::Serialize)]
struct UpdateInfo {
    version: String,
    notes: String,
}

#[tauri::command]
async fn check_update(webview: Webview, app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    ensure_ui(&webview)?;
    use tauri_plugin_updater::UpdaterExt;
    let updater = app.updater().map_err(|e| e.to_string())?;
    let Some(u) = updater.check().await.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    Ok(Some(UpdateInfo {
        version: u.version.clone(),
        notes: u.body.clone().unwrap_or_default(),
    }))
}

#[tauri::command]
async fn install_update(webview: Webview, app: AppHandle) -> Result<(), String> {
    ensure_ui(&webview)?;
    use tauri_plugin_updater::UpdaterExt;
    let updater = app.updater().map_err(|e| e.to_string())?;
    if let Some(u) = updater.check().await.map_err(|e| e.to_string())? {
        u.download_and_install(|_, _| {}, || {})
            .await
            .map_err(|e| e.to_string())?;
        #[cfg(not(windows))]
        app.restart();
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // WebView2 RAM ve CPU sınırlandırması (gereksiz arka plan servislerini ve aşırı JS heap büyümesini kısıtlar)
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        let mut args = String::from("--js-flags=--max-old-space-size=512 --renderer-process-limit=4 --disk-cache-size=52428800 --ignore-gpu-blocklist --enable-gpu-rasterization --enable-zero-copy --disable-features=msSmartScreenProtection,msWebOOUI,msPdfOOUI");
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let doh = std::path::PathBuf::from(local)
                .join("com.gamer.companion.browser")
                .join("doh.enabled");
            if doh.exists() {
                args.push_str(" --dns-over-https-mode=secure --dns-over-https-templates=https://cloudflare-dns.com/dns-query");
            }
        }
        std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", args);
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::new())
        .manage(tor::TorBridge::new())
        .setup(|app| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_icon(tauri::include_image!("icons/128x128.png"));
            }
            tabs::restore_session(app.handle());
            tabs::spawn_auto_discard(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_tabs,
            new_tab,
            activate_tab,
            close_tab,
            discard_tab,
            navigate,
            nav_action,
            reorder_tabs,
            toggle_keep_awake,
            toggle_mute,
            reopen_closed_tab,
            get_downloads,
            clear_downloads,
            open_download,
            set_content_rect,
            set_adblock,
            set_proxy,
            set_tor_vpn,
            set_doh,
            get_doh,
            detect_local_proxy,
            restart_app,
            check_update,
            install_update,
            set_discard_minutes,
            set_instant_suspend,
            set_webviews_visible,
            clear_browsing_data,
            get_stats
        ])
        .run(tauri::generate_context!())
        .expect("Tauri uygulaması başlatılamadı");
}
