# brain.md — Kindora güncel session durumu

> Kısa devralma notu. Konuşma dökümü değildir. Kurallar: [AGENTS.md](AGENTS.md).

## Son güncelleme

- **Tarih:** 2026-12-08 (+03, Europe/Istanbul)
- **Güncelleyen:** Claude Code — P1.E.6B.0 (ayrı ekran süreci, dış gözetmen) ve OBS-014 (taşıma düzeltmesi)

## Git durumu (son kontrol)

- **Branch:** `main`.
- **Prerelease'ler:**
  - `a031ab7` → `p1a-windows-test.2`
  - `2fb82cf` → `p1b-windows-test.1`
  - `584f4d1` → `p1c-windows-test.1`
  - `293e06a` → `p1d-windows-test.1`
- Güncel HEAD için `git log -1`.
- **Kimlik (depo-yerel):** `Mehmet Akar <11380904+mehmetakarim@users.noreply.github.com>`; AI attribution kapalı.

## Aktif hedef

**TASK-010 (P1.E): E.6B.0 kodlandı ve test edildi (macOS karar mantığı + Windows CI gerçek süreç, pencere ve LocalService); E.6B.1 (tam boyutlu pencere) için kullanıcı onayı bekleniyor.** Plan: [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md); karar: [ADR-0016](docs/decisions/0016-yerel-kindora-kisitlamasi-poc.md) (§13 zaman, §14 SQLite v2, §15 DEV dosyası, §16 agent entegrasyonu, §17 salt okunur IPC, §18 ekran yaşam döngüsü, §19 ayrı ekran süreci).

- **E.0 / E.1 / E.2:** tamam.
- **Zaman kararı:** varsayılan `resume_across_epoch = false`. Dönem = agent süreç ömrü; dönem değişince `FREE` / `epoch_changed`. PID tek başına kimlik değildir.
- **E.3:** `crates/restriction-store` — şema v2 (yalnız `restriction_state` tablosu), tek transaction'lı geçiş, güvenli hata davranışı. Yayımlanmış P1.D ikilisi v2 dosyayı değiştirmeden bellek içi çalışır.
- **E.4:** `crates/restriction-control` — `kindora-dev-restriction.json` katı ayrıştırıcısı ve Windows dosya güveni (sahip + DACL izin listesi; dosya **ve** klasör; açık tanıtıcı üzerinde). LocalService okur, yazamaz. Yönetici hesap aşar (ADR-0012).
- **E.5A:** `crates/windows-agent/src/restriction.rs` — **varsayılan kapalı**, yalnız `--dev-restriction` (DEV/CI). `Restricted` agent'ın **iç durumudur**.
  - Tekrar oynatma: kalıcı yüksek su işareti (`request_id` **artan** olmalı). Dönem: süreç başına OS rastgele sayısı; yeniden başlayan agent kısıtlamayı sürdürmez.
  - DEV dosyası yalnız agent klasöründen (E.4 güveni), 5 sn yoklama; geçersiz/güvensiz/silinmiş dosya etkin kısıtlamayı kaldırır. v1 → v2 yalnız `--dev-restriction-migrate` + doğrulanmış yedekle.
  - Gerçek cihazda etkin değil; gerçek veritabanı yükseltilmedi. CI kabulü Lenovo kabulü değildir.
- **E.5B:** salt okunur `GET_RESTRICTION` — uygulama/kaldırma komutu **yok**; helper yetkilendirmesi ve pipe güvenliği değişmedi.
  - Durumlar: `DISABLED` · `FREE` · `RESTRICTED` · `UNAVAILABLE` (geçici; hata bütçesi tüketmez) · `UNSUPPORTED` (eski agent; yalnız helper üretir).
  - Agent her adımda tek tutarlı anlık görüntü yayımlar (5 sn'den eskisi `UNAVAILABLE`). Köprü anlık görüntüsünde isteğe bağlı `restriction`; masaüstü arayüzü değiştirilmedi.
- **E.6A:** `crates/windows-session/src/surface/` — `RestrictionSurface`, **varsayılan kapalı**. CI kabulü: `1f6890b`'de 11 iş akışı PASS.
  - Pencere normal boyutlu bir **tanılama** penceresidir: tam ekran / en üstte / odak / kanca / girdi engelleme yok; kullanıcı kapatabilir. **Kullanım kısıtlaması sağlamaz.**
  - Görünürlük yalnız taze (≤ 4 sn), doğrulanmış `RESTRICTED` kanıtına dayanır; diğer her durum pencereyi kaldırır (fail-open). Pencerenin kapanması agent'ı değiştirmez.
- **E.6B.0:** ekran ayrı süreçte — `surface/{supervisor,process}.rs`. Yalnız `kindora-helper activity --dev-restriction-surface` (DEV/CI).
  - `activity` **pencere oluşturmaz**; `RESTRICTED` kanıtı varken `kindora-helper surface` başlatır, kalp atışıyla izler, sonlandırır. Ekran süreci = bir pencere ömrü.
  - Dış watchdog: kanıt kaybı 5 sn, kalp atışı 3 sn, UI takılması 3 sn. Gözetmen ölürse Job Object, donarsa ekran süreci 5 sn'de kendisi çıkar.
  - Sahiplik süreç tanıtıcısı + Job Object; denetim kanalında "göster" komutu yok. Agent, IPC ve helper politikası **değişmedi**.
  - Ekran süreci sonlansa da etkinlik raporlaması sürer.
- **Başlamadı (her biri ayrı onay):** E.6B.1 (tek monitör, en üstte olmayan tam boyut + kurtarma yolları), E.6B.2 (çoklu monitör), E.6B.3 (`TOPMOST`), E.7 (masaüstü gösterimi), E.8+. Kapılar: ADR-0016 §19.11.

**Kapanan aşamalar (geliştirme/test kabulü; üretim yayını değildir):**

- **TASK-009 (P1.D): Tamamlandı — Lenovo Acceptance PASS.**
  - D-01…D-10: 10/10 PASS (2026-10-31). D-11/D-12 isteğe bağlıydı, NOT RUN.
  - P1.D.1: kurtarma CI'da olay 107/129 ile kanıtlandı ([NOTE-010](docs/solutions.md)). Lenovo D-05 tekrarı PASS (00:29:04 planlı → 00:29:05 yeni PID).
- **TASK-008 (P1.C):** Lenovo temel kabul PASS.
  - C-11 NOT RUN.
  - Uyku 0, ölçülemeyen arttı ([NOTE-008](docs/solutions.md)).

## Gerçek durum (kısa)

- **Helper rolleri ([ADR-0015](docs/decisions/0015-bagimsiz-session-helper-ve-oturum-acilisi.md)):**
  - `kindora-helper activity`: arka plan raporlayıcısı; oturum başına tek örnek.
    - Kayıt: `%LOCALAPPDATA%\Kindora\helper\activity.log`.
    - Temiz olmayan çıkış izi; `WM_ENDSESSION` ile temiz kapanış.
  - `bridge`: masaüstü alt süreci; yalnız yedek raporlayıcı.
- **Agent:**
  - Tek raporlayıcı kiralaması: bağlantı kimliği, arka plan > köprü; kopma, susma veya konsol oturumu değişince bırakılır.
  - Raporlayıcı olayları SQLite'a yazılır; şema v1 değişmedi.
  - Bütün güç olayları kaydedilir.
- **Başlatma:**
  - Kullanıcı başına Zamanlanmış Görev `\Kindora\SessionHelper-<SID>`: `LeastPrivilege`, `InteractiveToken`, `conhost --headless`, N dk yeniden denetim, pilde çalışır.
  - Agent servisi `-AgentStartMode Auto` ile `auto`; her durumda kurtarma eylemleri kurulur.
  - Kurulum, kaldırma ve durum: `packaging/p1d/*.ps1`.
- **Taşıma:** boru okuması zaman aşımı iptaliyle yarışınca tamamlanan okumanın baytları artık korunur (OBS-014).
- **IPC:** altı komut (`PING`, `GET_STATUS`, `HEALTH_CHECK`, `REPORT_ACTIVITY`, `GET_SCREEN_TIME`, `GET_RESTRICTION`). Kural veya kısıtlama değiştiren komut yok.
- **Masaüstü:**
  - Ana görünümde "Arka plan ölçümü açık / yalnız pencere açıkken / yok".
  - Teknik tanılamada raporlayıcı ayrıntıları.
  - Masaüstü arka plan helper'ını başlatmaz ve durdurmaz.
- **Kapsam dışı:** kilit, engelleme, program kapatma, uzaktan kontrol, ebeveyn yetkilendirmesi, Supabase, Flutter.
- **Ortam:** macOS 27 arm64, Rust 1.94 (workspace 1.89), Node 24 (`~/.nvm`). Windows: GitHub `windows-2022`.

## Son doğrulamalar (2026-12-08)

- **macOS:** `cargo fmt --check`, clippy (workspace + SQLite'sız crate'ler için Windows hedefi), `cargo test --workspace` PASS (235 test).
- **Windows CI:** sonuçlar ve çalıştırma bağlantıları [TASK-010](docs/tasks.md) içinde (E.6B.0: `windows-p1e6b0` gerçek ayrı süreç, pencere ve LocalService agent'ıyla 18 senaryo; regresyon p1a–p1d, p1e1, p1e3, p1e4, p1e5a, p1e5b, p1e6a, bug012). `main` sonuçları tamamlanmadan PASS sayılmaz.
- **OBS-013:** `windows-bug012` betiği sağlamlaştırıldı (yeniden bağlanan eski helper = geçersiz ölçüm; sınır aşılırsa INCONCLUSIVE). Ayrıntı: [docs/solutions.md](docs/solutions.md).

## Çalıştırılmamış testler

- P1.D isteğe bağlı: D-11 (uyku), D-12 (kullanıcı değiştirme) — NOT RUN.
- Hiçbir aşamada doğrulanmayanlar: Windows Home, %125/%150 ölçek, standart kullanıcı hesabı.
- E.4: Lenovo'daki `C:\Program Files\KindoraDev` sahipliği/DACL'i; ayrı standart hesapla deneme (CI'da kısıtlı belirteçle taklit edildi) — NOT RUN.
- E.5A: Lenovo kurulumu ve gerçek veritabanında geçiş; gerçek uyku/yeniden başlatma sırasında kısıtlama; güç kesintisinde yedek/geçiş — NOT RUN.
- E.6A / E.6B.0: Lenovo; Zamanlanmış Görev ile başlatılan helper'da ekran süreci; çoklu monitör; %125/%150; gözetmen ve ekran sürecinin birlikte donması; oturum kilidi/uyku/kullanıcı değiştirme sırasında ekran; saatler süren çalıştırma — NOT RUN.
- E.5B: Lenovo'da `GET_RESTRICTION`; gerçek uyku/uyanma sırasında bayat anlık görüntü; masaüstü gösterimi (yok) — NOT RUN.

## Açık kararlar ve riskler

- **Yönetici hesap:** servis, görev ve dosyalar değiştirilebilir; tespit edilir, engellenmez (ADR-0012).
- **`conhost --headless`:** belgelenmemiş bir parametreye bağımlılık.
- **Kurtarma aralığı:** zamanlanmış denetime bağlı (en çok 5 dk).
- **BUG-011 (eski OBS-011):** düzeltildi. Gerçek oturum kapatma ile Lenovo doğrulaması isteğe bağlı, NOT RUN.
- **ADR durumları:**
  - ADR-0013/0014/0015 **Kabul edildi** (K-8, 2026-10-31); açık riskler korunur.
  - ADR-0006/0007/0011 Önerildi; ADR-0008…0010 açık.
- **BUG-012 (düzeltildi, TASK-011):** helper `UNAVAILABLE` yanıtını artık geçici sayıyor. Agent hâlâ bu yanıtları bağlantı hata bütçesine sayar (motor ~16 sn hazır olmazsa yeniden bağlanma).
- **E.4/E.5A açık riskler:** üst klasör DACL'i değerlendirilmez; kurulum betiği sahipliği açıkça ayarlamalı (aksi hâlde istek reddedilir — güvenli yön). İşaret kalıcı yükselir: çok büyük `request_id` veya okunamayan kayıt sonraki istekleri reddettirir (kısıtlama yok); kurtarma yönetici eylemi (satırı silmek), betiği yok. Yayımlanmış P1.D ikilisi v2 dosyada kalıcı çalışmaz; veriyle geri dönüş yedeği yerine koymakla olur.
- **E.5B açık riskler:** köprü anlık görüntüsü en çok ~3 sn eskidir (süre gösterecek arayüz hesaba katmalı); `request_id` ve dönem etiketi yalnız tanılama içindir; okuyucusu takılı kalan masaüstünde köprü bloke olabilir ([NOTE-013](docs/solutions.md), sınanmadı).
- **E.6B.0 açık riskler:** gözetmen ve ekran süreci **birlikte** donarsa pencere kalır (garanti yok). Gözetmen UI yaşı için ekran sürecinin bildirimine güvenir. Agent çalışmıyorken aynı kullanıcının bir programı boru adını alıp sahte `RESTRICTED` verebilir (helper sunucuyu doğrulamıyor) — tam ekrandan önce karar gerekir. Üst süreç doğrulaması aynı kullanıcıya karşı güvenlik sınırı değildir.
- **OBS-014 (düzeltildi):** Windows boru taşıması okuma zaman aşımı anında gelen baytları atıyordu → `MessageTooLarge` + kendiliğinden yeniden bağlanma. Kanıt ve sınırlar: [docs/solutions.md](docs/solutions.md). Düzeltme sonrası ≥ 1 saatlik çalıştırma yapılmadı.
- **Teslim:** kurucu ve imzalama yok. R-14 (Bootstrap 6 alfa).

## Sonraki somut adım (öneri — otomatik başlatma yetkisi değildir)

1. Kullanıcı onayıyla **E.6B.1** — tek monitörde, en üstte olmayan tam boyutlu pencere; önce kurtarma yolları kanıtı. Kabul kriterleri: [ADR-0016 §19.11](docs/decisions/0016-yerel-kindora-kisitlamasi-poc.md). Öncesinde iki karar: birlikte donma riski ve agent kimliği doğrulaması.
2. Uzak geçici dallar `p1e1-obs011`, `wp-a-bug012`, `wp-b-p1e4`, `wp-e5a-agent`, `wp-e5b`, `wp-obs013`, `wp-e6a`, `wp-obs014`, `wp-obs014-fix`, `wp-e6b0` duruyor; silinmesi kullanıcı kararı.

## İlgili belgeler

[AGENTS.md](AGENTS.md) · [docs/architecture.md](docs/architecture.md) · [docs/tasks.md](docs/tasks.md) · [docs/decisions/](docs/decisions/README.md) · [docs/background/p1d-background-helper.md](docs/background/p1d-background-helper.md) · [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md) · [docs/screen-time/p1c-screen-time.md](docs/screen-time/p1c-screen-time.md) · [docs/solutions.md](docs/solutions.md)
