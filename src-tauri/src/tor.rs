//! Dahili Tor Ağı (Arti) + yerel SOCKS5 köprüsü.
//!
//! * Yalnızca kullanıcı Tor VPN'i açtığında başlatılır (kapalıyken 0 MB RAM / %0 CPU).
//! * Harici `tor.exe`, sürücü veya yönetici izni gerektirmez.

use arti_client::config::TorClientConfigBuilder;
use arti_client::TorClient;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tor_rtcompat::PreferredRuntime;

pub struct TorBridge {
    state: Mutex<Option<Running>>,
}

struct Running {
    port: u16,
    _client: Arc<TorClient<PreferredRuntime>>,
}

impl TorBridge {
    pub fn new() -> Self {
        Self { state: Mutex::new(None) }
    }

    /// Tor istemcisini (ilk seferde) başlatır, yerel SOCKS5 portunu döner.
    pub async fn ensure_started(&self, data_dir: PathBuf) -> Result<u16, String> {
        let mut guard = self.state.lock().await;
        if let Some(r) = guard.as_ref() {
            return Ok(r.port);
        }

        let tor_dir = data_dir.join("tor");
        let cfg = TorClientConfigBuilder::from_directories(tor_dir.join("state"), tor_dir.join("cache"))
            .build()
            .map_err(|e| format!("Tor yapılandırma hatası: {e}"))?;

        let client = TorClient::create_bootstrapped(cfg)
            .await
            .map_err(|e| format!("Tor ağına bağlanılamadı: {e}"))?;

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("Yerel SOCKS5 portu açılamadı: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();

        let c_accept = client.clone();
        tauri::async_runtime::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let tc = c_accept.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = handle_socks5(stream, tc).await;
                });
            }
        });

        *guard = Some(Running { port, _client: client });
        Ok(port)
    }
}

/// Minimal SOCKS5 (CONNECT) sunucusu -> Arti TorClient.
async fn handle_socks5(mut s: TcpStream, tor: Arc<TorClient<PreferredRuntime>>) -> Result<(), String> {
    let mut head = [0u8; 2];
    s.read_exact(&mut head).await.map_err(|e| e.to_string())?;
    if head[0] != 5 {
        return Err("SOCKS5 değil".into());
    }
    let mut methods = vec![0u8; head[1] as usize];
    s.read_exact(&mut methods).await.map_err(|e| e.to_string())?;
    s.write_all(&[5, 0]).await.map_err(|e| e.to_string())?; // kimlik doğrulama yok

    let mut req = [0u8; 4];
    s.read_exact(&mut req).await.map_err(|e| e.to_string())?;
    if req[1] != 1 {
        let _ = s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        return Err("Yalnızca CONNECT desteklenir".into());
    }

    let host: String = match req[3] {
        1 => {
            let mut ip = [0u8; 4];
            s.read_exact(&mut ip).await.map_err(|e| e.to_string())?;
            Ipv4Addr::from(ip).to_string()
        }
        3 => {
            let mut len = [0u8; 1];
            s.read_exact(&mut len).await.map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; len[0] as usize];
            s.read_exact(&mut buf).await.map_err(|e| e.to_string())?;
            String::from_utf8_lossy(&buf).into_owned()
        }
        4 => {
            let mut ip = [0u8; 16];
            s.read_exact(&mut ip).await.map_err(|e| e.to_string())?;
            Ipv6Addr::from(ip).to_string()
        }
        _ => return Err("Geçersiz adres tipi".into()),
    };

    let mut port_b = [0u8; 2];
    s.read_exact(&mut port_b).await.map_err(|e| e.to_string())?;
    let port = u16::from_be_bytes(port_b);

    let mut tor_stream = match tor.connect((host.as_str(), port)).await {
        Ok(ts) => ts,
        Err(e) => {
            let _ = s.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            return Err(format!("Tor bağlantı hatası: {e}"));
        }
    };

    let _ = SocketAddr::from(([127, 0, 0, 1], 0));
    s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
        .map_err(|e| e.to_string())?;
    let _ = tokio::io::copy_bidirectional(&mut s, &mut tor_stream).await;
    Ok(())
}
