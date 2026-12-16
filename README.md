# 🎮 Gamer Companion Browser

Oyun oynarken ikinci monitörde veya arka planda kullanılmak üzere **Tauri v2 + WebView2** ile geliştirilmiş, ultra hafif, düşük RAM tüketimli yardımcı masaüstü tarayıcısı.

> **Not:** Bu uygulama bir oyun üstü (overlay) uygulaması **değildir**. Standart bir Windows penceresi olarak çalışır, oyunlara müdahale etmez (*Always on Top* veya *Click-Through* içermez) ve anti-cheat riski taşımaz.

---

## ⬇️ İndirme ve Kurulum

En güncel Windows kurulum dosyasını (**`setup.exe`**) GitHub Releases üzerinden indirebilirsiniz:

- 📦 **[Son Sürümü İndir (Releases)](https://github.com/alowns59/gamer-companion-browser/releases/latest)**
- ⚡ **[Doğrudan İndir — v1.0.0 (`Gamer.Companion.Browser_1.0.0_x64-setup.exe`)](https://github.com/alowns59/gamer-companion-browser/releases/download/v1.0.0/Gamer.Companion.Browser_1.0.0_x64-setup.exe)**

Kurulum yaptıktan sonra yeni sürümleri uygulama içinden (**Ayarlar ⚙ > Hakkında > Denetle**) otomatik olarak güncelleyebilirsiniz.

---

## ✨ Özellikler

- **💤 Otomatik ve Manuel Sekme Uyutma (Tab Discarding):** Arka planda 5 dakikadan uzun süre kullanılmayan (veya sizin "Sekme Uyut" dediğiniz) sekmelerin WebView2 nesnesi bellekten silinir; yalnızca başlık ve URL tutulur. Tıklandığında (YouTube video URL'leri dahil) kaldığınız yerden yeniden yüklenir.
- **🛡 Dahili Reklam Engelleyici (EasyList tarzı):** WebView2 ağ katmanında (`WebResourceRequested`) reklam/izleyici isteklerini ağa çıkmadan engeller.
- **📊 Canlı RAM ve CPU Göstergesi:** Uygulama ve tüm WebView2 alt süreçlerinin Görev Yöneticisi ile uyumlu toplam özel belleğini (`MB`) gösterir.
- **🔊 Sekme Başına Ses Kapatma:** Sekme üzerinden tek tıkla veya `Ctrl+M` ile ses kapatma/açma.
- **⬇ Dahili İndirme Yöneticisi (`Ctrl+J`):** İndirilen dosyaları takip etme, doğrudan açma veya klasörde gösterme.
- **📝 Sol Hızlı Erişim Paneli:** Özelleştirilebilir site kısayolları, dahili not defteri, yer imleri ve daraltılabilir ikon şeridi.
- **🕘 Oturum Kurtarma & Geçmiş (`Ctrl+H`):** Çıkışta açık sekmeler kaydedilir, sonraki açılışta yalnızca aktif sekme yüklenir (diğerleri 0 MB uyku modunda açılır).
- **🔒 Güvenlik:** Harici sitelerin çalıştığı child WebView'larda Tauri API erişimi tamamen kapalıdır ve site çerezleri arayüzden ayrı bir profilde tutulur.

---

## ⌨️ Kısayollar (Chrome ile Uyumlu)

| Kısayol | İşlev |
|---|---|
| `Ctrl+T` | Yeni sekme |
| `Ctrl+Shift+T` | Kapatılan sekmeyi geri aç |
| `Ctrl+W` / `Ctrl+F4` | Sekmeyi kapat |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Sonraki / önceki sekme |
| `Ctrl+1` … `Ctrl+9` | Sekmeye geç (`9`: son sekme) |
| `Ctrl+L` / `Alt+D` / `F6` | Adres / arama çubuğuna odaklan |
| `Ctrl+R` / `F5` | Sayfayı yenile |
| `Alt+←` / `Alt+→` | Geri / İleri |
| `Ctrl+F` | Sayfada bul |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Yakınlaştır / Uzaklaştır / Sıfırla |
| `Ctrl+M` | Sekme sesini kapat / aç |
| `Ctrl+D` | Yer imi ekle / kaldır |
| `Ctrl+H` | Geçmiş |
| `Ctrl+J` | İndirmeler |
| `Ctrl+B` | Sol paneli aç / kapat |
| `Esc` | Açık menüyü kapat |

---

## 🛠️ Geliştirme (Kaynak Koddan Derleme)

Gereksinimler: **Node.js**, **Rust** (`cargo`) ve Windows **WebView2**.

```powershell
npm install
npm run dev      # Geliştirme modunda çalıştır
npm run build    # Release .exe ve NSIS kurulum paketi üret
```
