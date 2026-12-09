# brain.md — Kindora güncel session durumu

> Kısa devralma notu. Konuşma dökümü değildir. Kurallar: [AGENTS.md](AGENTS.md).

## Son güncelleme

- **Tarih:** 2026-12-09 (+03, Europe/Istanbul)
- **Güncelleyen:** Claude Code — P1.E.6B.0B (OBS-016 watchdog güvenilirliği; §21 kararı; OBS-015 semantik notu)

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

**TASK-010 (P1.E): E.6B.0, E.6B.0A ve E.6B.0B kodlandı ve test edildi (macOS karar mantığı + Windows CI gerçek süreç, pencere ve LocalService). E.6B.1 (tam boyutlu pencere) başlamadı; kullanıcının ayrı onayını bekliyor.** Plan: [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md); karar: [ADR-0016](docs/decisions/0016-yerel-kindora-kisitlamasi-poc.md) (§13 zaman, §14 SQLite v2, §15 DEV dosyası, §16 agent entegrasyonu, §17 salt okunur IPC, §18 ekran yaşam döngüsü, §19 ayrı ekran süreci, §20 agent kimliği, §21 birlikte donma, §22 watchdog güvenilirliği).

- **E.0 / E.1 / E.2:** tamam.
- **Zaman kararı:** varsayılan `resume_across_epoch = false`. Dönem = agent süreç ömrü; dönem değişince `FREE` / `epoch_changed`. PID tek başına kimlik değildir.
- **E.3:** `crates/restriction-store` — şema v2 (yalnız `restriction_state` tablosu), tek transaction'lı geçiş, güvenli hata davranışı. Yayımlanmış P1.D ikilisi v2 dosyayı değiştirmeden bellek içi çalışır.
- **E.4:** `crates/restriction-control` — `kindora-dev-restriction.json` katı ayrıştırıcısı ve Windows dosya güveni (sahip + DACL izin listesi; dosya **ve** klasör; açık tanıtıcı üzerinde). LocalService okur, yazamaz. Yönetici hesap aşar (ADR-0012).
- **E.5A:** `crates/windows-agent/src/restriction.rs` — **varsayılan kapalı**, yalnız `--dev-restriction` (DEV/CI). `Restricted` agent'ın **iç durumudur**; tekrar oynatma koruması, dönem kimliği, v1 → v2 yalnız doğrulanmış yedekle (ADR-0016 §16).
  - Gerçek cihazda etkin değil; gerçek veritabanı yükseltilmedi. CI kabulü Lenovo kabulü değildir.
- **E.5B:** salt okunur `GET_RESTRICTION` — uygulama/kaldırma komutu **yok**; durumlar `DISABLED` · `FREE` · `RESTRICTED` · `UNAVAILABLE` · `UNSUPPORTED` (ADR-0016 §17).
- **E.6A:** `crates/windows-session/src/surface/` — `RestrictionSurface`, **varsayılan kapalı**. CI kabulü: `1f6890b`'de 11 iş akışı PASS.
  - Pencere normal boyutlu bir **tanılama** penceresidir: tam ekran / en üstte / odak / kanca / girdi engelleme yok; kullanıcı kapatabilir. **Kullanım kısıtlaması sağlamaz.**
  - Görünürlük yalnız taze (≤ 4 sn), doğrulanmış `RESTRICTED` kanıtına dayanır; diğer her durum pencereyi kaldırır (fail-open). Pencerenin kapanması agent'ı değiştirmez.
- **E.6B.0:** ekran ayrı süreçte — `surface/{supervisor,process}.rs`. Yalnız `kindora-helper activity --dev-restriction-surface` (DEV/CI).
  - `activity` **pencere oluşturmaz**; `RESTRICTED` kanıtı varken `kindora-helper surface` başlatır, kalp atışıyla izler, sonlandırır (kanıt kaybı 5 sn, kalp atışı 3 sn, UI takılması 3 sn). Gözetmen ölürse Job Object, donarsa ekran süreci 5 sn'de kendisi çıkar.
  - Sahiplik süreç tanıtıcısı + Job Object; denetim kanalında "göster" komutu yok. Ekran süreci sonlansa da raporlama sürer.
- **E.6B.0A:** ekran rolleri agent sunucusunu doğrular — `ipc-protocol/src/transport/server_identity.rs`.
  - Üç katman: boru sahibi `LocalService`; SCM'de `KindoraAgentDev` çalışıyor (LocalService, kendi süreci, helper klasöründeki agent dosyası); sunucu PID'i = servis PID'i. Doğrulanamayan sunucuya sorgu gönderilmez → ekran yok.
  - Yalnız gözetmen ve ekran süreci doğrular. Agent, protokol, boru DACL'i, servis kurulumu **değişmedi**. Yönetici yetkili saldırgana karşı garanti yok.
  - Birlikte donma: yalnız karar belgesi (ADR-0016 §21); yeni süreç/servis/görev eklenmedi.
- **E.6B.0B (OBS-016):** ekran sürecinin UI iş parçacığı dosya sistemine dokunmaz ve kayıt yazılırken tutulan kilidi beklemez (`surface/win32.rs`).
  - DEV takılma dosyalarını yalnız `surface-dev-flags` iş parçacığı okur (bayrak yoksa başlatılmaz). "UI yaşı" = ileti döngüsünün canlılığı. Eşikler (UI 3 sn, kalp atışı 3 sn, kanıt 5 sn) değişmedi.
  - Gerçek takılma ve yanlış pozitif ayrı testlerde: `surface_window.rs`, `ci/p1e6b0b-watchdog.ps1` (`windows-p1e6b0b`).
  - Birlikte donma: A seçeneği **koşullu onaylandı** (§21.5) — E.6B.1'de kurtarma yollarının gerçek kanıtı zorunlu; `TOPMOST` için geçerli değil.
- **Başlamadı (her biri ayrı onay):** E.6B.1 (tek monitör, en üstte olmayan tam boyut + kurtarma yolları), E.6B.2 (çoklu monitör), E.6B.3 (`TOPMOST`), E.7 (masaüstü gösterimi), E.8+. Kapılar: ADR-0016 §19.11.

**Kapanan aşamalar (geliştirme/test kabulü; üretim yayını değildir):**

- **TASK-009 (P1.D): Tamamlandı — Lenovo Acceptance PASS** (D-01…D-10; D-11/D-12 NOT RUN).
- **TASK-008 (P1.C):** Lenovo temel kabul PASS (C-11 NOT RUN).

## Gerçek durum (kısa)

- **Helper rolleri ([ADR-0015](docs/decisions/0015-bagimsiz-session-helper-ve-oturum-acilisi.md)):**
  - `kindora-helper activity`: arka plan raporlayıcısı; oturum başına tek örnek.
  - `bridge`: masaüstü alt süreci; yalnız yedek raporlayıcı.
- **Agent:** tek raporlayıcı kiralaması (arka plan > köprü); olaylar SQLite'ta, şema v1.
- **Başlatma:** kullanıcı başına Zamanlanmış Görev `\Kindora\SessionHelper-<SID>` (yöneticisiz); betikler `packaging/p1d/*.ps1`.
- **Taşıma:** boru okuması zaman aşımı iptaliyle yarışınca tamamlanan okumanın baytları artık korunur (OBS-014).
- **IPC:** altı komut (`PING`, `GET_STATUS`, `HEALTH_CHECK`, `REPORT_ACTIVITY`, `GET_SCREEN_TIME`, `GET_RESTRICTION`). Kural veya kısıtlama değiştiren komut yok.
- **Masaüstü:** ölçüm durumunu gösterir; arka plan helper'ını başlatmaz/durdurmaz.
- **Kapsam dışı:** kilit, engelleme, program kapatma, uzaktan kontrol, ebeveyn yetkilendirmesi, Supabase, Flutter.
- **Ortam:** macOS 27 arm64, Rust 1.94 (workspace 1.89), Node 24 (`~/.nvm`). Windows: GitHub `windows-2022`.

## Son doğrulamalar (2026-12-09)

- **macOS:** `cargo fmt --check`, clippy (workspace + SQLite'sız crate'ler için Windows hedefi), `cargo test --workspace` PASS.
- **Windows CI:** sonuçlar ve çalıştırma bağlantıları [TASK-010](docs/tasks.md) içinde (E.6B.0: `windows-p1e6b0` gerçek ayrı süreç, pencere ve LocalService agent'ıyla 18 senaryo; regresyon p1a–p1d, p1e1, p1e3, p1e4, p1e5a, p1e5b, p1e6a, bug012). `main` `f77dd32`: 12 iş akışının hepsi PASS. `main` `0f5ce3e` (yalnız belge): 11 PASS, 1 FAIL (`windows-p1e5a`, test kusuru BUG-014). E.6B.0A: `main` `3d88b2f` ve `4612622` 13 / 13 PASS; dayanıklılık 1 FAIL (OBS-016), 2 PASS. E.6B.0B: `main` `423c57b` 14 / 14 PASS, dayanıklılık 3 / 3 PASS — her aşama TASK-010'da ayrı blokta.
- **OBS-013:** `windows-bug012` betiği sağlamlaştırıldı (yeniden bağlanan eski helper = geçersiz ölçüm; sınır aşılırsa INCONCLUSIVE). Ayrıntı: [docs/solutions.md](docs/solutions.md).

## Çalıştırılmamış testler

- P1.D isteğe bağlı: D-11 (uyku), D-12 (kullanıcı değiştirme) — NOT RUN.
- Hiçbir aşamada doğrulanmayanlar: Windows Home, %125/%150 ölçek, standart kullanıcı hesabı.
- E.4: Lenovo'daki `C:\Program Files\KindoraDev` sahipliği/DACL'i; ayrı standart hesapla deneme (CI'da kısıtlı belirteçle taklit edildi) — NOT RUN.
- E.5A: Lenovo kurulumu ve gerçek veritabanında geçiş; gerçek uyku/yeniden başlatma sırasında kısıtlama; güç kesintisinde yedek/geçiş — NOT RUN.
- E.6A / E.6B.0: Lenovo; Zamanlanmış Görev ile başlatılan helper'da ekran süreci; çoklu monitör; %125/%150; gözetmen ve ekran sürecinin birlikte donması; oturum kilidi/uyku/kullanıcı değiştirme sırasında ekran; 60 dakikadan uzun çalıştırma — NOT RUN.
- E.6B.0B: OBS-016 olayının yeniden üretimi; kayıt yazımının UI iş parçacığında bloke olması; 60 dakikadan uzun tek çalıştırma — NOT RUN.
- E.6B.0A: standart (yükseltilmemiş) hesapta kimlik doğrulaması; gerçek servis çalışırken başka LocalService sürecinin boruyu tutması (yalnız birim testi); hayalet pencere davranışı — NOT RUN.
- E.5B: Lenovo'da `GET_RESTRICTION`; gerçek uyku/uyanma sırasında bayat anlık görüntü; masaüstü gösterimi (yok) — NOT RUN.

## Açık kararlar ve riskler

- **Yönetici hesap:** servis, görev ve dosyalar değiştirilebilir; tespit edilir, engellenmez (ADR-0012).
- **`conhost --headless`:** belgelenmemiş bir parametreye bağımlılık.
- **Kurtarma aralığı:** zamanlanmış denetime bağlı (en çok 5 dk).
- **BUG-011 (eski OBS-011):** düzeltildi. Gerçek oturum kapatma ile Lenovo doğrulaması isteğe bağlı, NOT RUN.
- **ADR durumları:** 0013/0014/0015 Kabul edildi; 0006/0007/0011 Önerildi; 0008…0010 açık.
- **BUG-012 (düzeltildi, TASK-011):** helper `UNAVAILABLE` yanıtını artık geçici sayıyor. Agent hâlâ bu yanıtları bağlantı hata bütçesine sayar (motor ~16 sn hazır olmazsa yeniden bağlanma).
- **E.4/E.5A açık riskler:** üst klasör DACL'i değerlendirilmez; kurulum betiği sahipliği açıkça ayarlamalı (aksi hâlde istek reddedilir — güvenli yön). İşaret kalıcı yükselir: çok büyük `request_id` veya okunamayan kayıt sonraki istekleri reddettirir (kısıtlama yok); kurtarma yönetici eylemi (satırı silmek), betiği yok. Yayımlanmış P1.D ikilisi v2 dosyada kalıcı çalışmaz; veriyle geri dönüş yedeği yerine koymakla olur.
- **E.5B açık riskler:** köprü anlık görüntüsü en çok ~3 sn eskidir (süre gösterecek arayüz hesaba katmalı); `request_id` ve dönem etiketi yalnız tanılama içindir; okuyucusu takılı kalan masaüstünde köprü bloke olabilir ([NOTE-013](docs/solutions.md), sınanmadı).
- **E.6B.0 açık riskler:** gözetmen ve ekran süreci **birlikte** donarsa pencere kalır (garanti yok; ADR-0016 §21.5: A koşullu onaylandı, `TOPMOST` öncesi üçüncü gözetim yeniden ele alınır). Gözetmen UI yaşı için ekran sürecinin bildirimine güvenir. Üst süreç doğrulaması aynı kullanıcıya karşı güvenlik sınırı değildir.
- **E.6B.0A açık riskler:** LocalService olarak kod çalıştırabilen saldırgana karşı PID katmanının yeterliliği kanıtlanmadı (kesin ayrım servis SID'i ister; kurulum değişikliği, ayrı onay). Standart hesapta SCM sorgusu sınanmadı (başarısızlık yönü: ekran yok).
- **OBS-016:** tarihsel olay (düzeltme öncesi 36 kısıtlamada 1 `ui_stalled`) **kök nedeni kanıtlanmadı**. Sağlamlaştırma sonrası üç 60 dakikalık çalıştırma temiz (0 öldürme, en uzun UI adım aralığı 435 ms). Kalan risk: pencere durumu değişirken UI iş parçacığının yazdığı kayıt satırı (ADR-0016 §22.5).
- **OBS-015:** süre tam vaktinde biterken neden etiketi ara sıra `expired` yerine `hard_deadline` olur (1 ms saat farkı). Testler daraltıldı; semantik önerisi yazıldı (küçük pay `ε` ile `expired`), **uygulanmadı**, ayrı onay ister ([docs/solutions.md](docs/solutions.md)).
- **OBS-014 (düzeltildi):** Windows boru taşıması okuma zaman aşımı anında gelen baytları atıyordu → `MessageTooLarge` + kendiliğinden yeniden bağlanma. Kanıt ve sınırlar: [docs/solutions.md](docs/solutions.md). Düzeltme sonrası 60 dakikalık çalıştırma: TASK-010 (E.6B.0A).
- **Teslim:** kurucu ve imzalama yok. R-14 (Bootstrap 6 alfa).

## Sonraki somut adım (öneri — otomatik başlatma yetkisi değildir)

1. Kullanıcı kararı: E.6B.1 için GO / NO-GO. GO verilirse ilk iş kurtarma yollarının **iki süreç donmuşken** gerçek kanıtıdır (ADR-0016 §21.5, kabul kriterleri §19.11); tek monitör, en üstte olmayan tam boyut.
2. İsteğe bağlı kararlar: OBS-015 etiket semantiği (E.2 değişikliği); UI iş parçacığındaki geçiş kayıtlarının ayrı iş parçacığına alınması (§22.5).
3. Uzak geçici dallar `p1e1-obs011`, `wp-a-bug012`, `wp-b-p1e4`, `wp-e5a-agent`, `wp-e5b`, `wp-obs013`, `wp-e6a`, `wp-obs014`, `wp-obs014-fix`, `wp-e6b0`, `wp-e6b0a`, `wp-e6b0a-r2`, `wp-e6b0a-final`, `wp-e6b0b` duruyor; silinmesi kullanıcı kararı.

## İlgili belgeler

[AGENTS.md](AGENTS.md) · [docs/architecture.md](docs/architecture.md) · [docs/tasks.md](docs/tasks.md) · [docs/decisions/](docs/decisions/README.md) · [docs/background/p1d-background-helper.md](docs/background/p1d-background-helper.md) · [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md) · [docs/screen-time/p1c-screen-time.md](docs/screen-time/p1c-screen-time.md) · [docs/solutions.md](docs/solutions.md)
