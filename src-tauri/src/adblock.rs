//! Hafif reklam/izleyici engelleyici.
//!
//! * Domain kuralları: `HashSet` ile O(derinlik) arama (host + üst alan adları).
//! * Yol kuralları: `|` ile başlayan satırlar, URL içinde alt-dize olarak aranır.
//! * Windows'ta WebView2'nin `WebResourceRequested` olayına bağlanır: istek
//!   AĞA ÇIKMADAN iptal edilir (sahte 403 yanıtı) => RAM + bant genişliği tasarrufu.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

const RAW_LIST: &str = include_str!("blocklist.txt");

pub struct AdBlock {
    domains: HashSet<&'static str>,
    patterns: Vec<&'static str>,
    pub enabled: AtomicBool,
    pub blocked: AtomicU64,
}

impl AdBlock {
    pub fn new() -> Arc<Self> {
        let mut domains = HashSet::new();
        let mut patterns = Vec::new();
        for line in RAW_LIST.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(p) = line.strip_prefix('|') {
                patterns.push(p);
            } else {
                // "unity3d.com/ads" gibi satırlar yol kuralı gibi davranır
                if line.contains('/') {
                    patterns.push(line);
                } else {
                    domains.insert(line);
                }
            }
        }
        Arc::new(Self {
            domains,
            patterns,
            enabled: AtomicBool::new(true),
            blocked: AtomicU64::new(0),
        })
    }

    /// `true` => istek engellenmeli.
    pub fn should_block(&self, url: &str) -> bool {
        if !self.enabled.load(Ordering::Relaxed) {
            return false;
        }
        let lower = url.to_ascii_lowercase();
        let rest = match lower.split_once("://") {
            Some((_, r)) => r,
            None => return false,
        };
        let host_end = rest.find(|c| c == '/' || c == '?' || c == '#').unwrap_or(rest.len());
        let authority = &rest[..host_end];
        let host = authority.rsplit('@').next().unwrap_or(authority);
        let host = host.split(':').next().unwrap_or(host);

        // host = a.b.c.com => "a.b.c.com", "b.c.com", "c.com" kontrol edilir
        let mut h = host;
        loop {
            if self.domains.contains(h) {
                return true;
            }
            match h.split_once('.') {
                Some((_, parent)) if parent.contains('.') => h = parent,
                _ => break,
            }
        }
        self.patterns.iter().any(|p| lower.contains(p))
    }

    pub fn count_block(&self) {
        self.blocked.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(windows)]
pub fn install<R: tauri::Runtime>(webview: &tauri::Webview<R>, adblock: Arc<AdBlock>) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{take_pwstr, WebResourceRequestedEventHandler};
    use windows::core::{w, Interface};

    let _ = webview.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else { return };
        let Ok(core2) = core.cast::<ICoreWebView2_2>() else { return };
        let Ok(env) = core2.Environment() else { return };

        // Yalnızca reklam/izleyici olabilecek kaynak türlerini filtrele;
        // DOCUMENT, MEDIA (canlı yayın video parçaları), FONT ve STYLESHEET için COM çağrısı yapılmaz => düşük CPU.
        for ctx in [
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER,
        ] {
            let _ = core.AddWebResourceRequestedFilter(w!("*"), ctx);
        }

        let mut token = Default::default();
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
            args.ResourceContext(&mut ctx)?;
            if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                return Ok(()); // kullanıcının gittiği sayfayı asla engelleme
            }
            let req = args.Request()?;
            let mut uri = windows::core::PWSTR::null();
            req.Uri(&mut uri)?;
            let uri = take_pwstr(uri);
            if adblock.should_block(&uri) {
                adblock.count_block();
                let resp = env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                args.SetResponse(&resp)?;
            }
            Ok(())
        }));
        let _ = core.add_WebResourceRequested(&handler, &mut token);
    });
}

#[cfg(not(windows))]
pub fn install<R: tauri::Runtime>(_: &tauri::Webview<R>, _: Arc<AdBlock>) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_subdomains_and_paths() {
        let ab = AdBlock::new();
        assert!(ab.should_block("https://securepubads.g.doubleclick.net/gpt/x.js"));
        assert!(ab.should_block("https://example.com/pagead/ads?x=1"));
        assert!(!ab.should_block("https://eldenring.wiki.fextralife.com/Maps"));
        assert!(!ab.should_block("https://notdoubleclick.net.example.org/"));
    }
}
