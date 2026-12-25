# brain.md — Kindora güncel session durumu

> Kısa devralma notu. Konuşma dökümü değildir. Kurallar: [AGENTS.md](AGENTS.md).

## Son güncelleme

- **Tarih:** 2026-12-25 (+03, Europe/Istanbul)
- **Güncelleyen:** Claude Code — P2.A yerel ebeveyn paneli; `wp-p2a` → `main` fast-forward

## Git durumu (son kontrol)

- **Branch:** `main`. P2.A (`wp-p2a` `58fd578`) 2026-12-25'te kullanıcı onayıyla fast-forward ile birleştirildi; `main` `58fd578` 21 / 21 PASS. P1.F (`wp-f` `77f95fd`) 2026-12-25'te kullanıcı onayıyla fast-forward ile birleştirildi. E.7 (`wp-e7` `ed1b2f5`) 2026-12-25'te kullanıcı onayıyla fast-forward ile birleştirildi. E.6B.2 (`wp-e6b2` `0f521d9`) ve Lenovo araçları (`wp-lenovo-l0` `38a9820`, birleştirme `1374b2d`) 2026-12-24'te kullanıcı onayıyla birleştirildi; paket commit'i `2ca45a1`.
- **Prerelease'ler:**
  - `a031ab7` → `p1a-windows-test.2`
  - `2fb82cf` → `p1b-windows-test.1`
  - `584f4d1` → `p1c-windows-test.1`
  - `293e06a` → `p1d-windows-test.1`
- Güncel HEAD için `git log -1`.
- **Kimlik (depo-yerel):** `Mehmet Akar <11380904+mehmetakarim@users.noreply.github.com>`; AI attribution kapalı.

## Aktif hedef

**TASK-013 (P2.A): yerel ebeveyn paneli kodlandı, test edildi ve `main`'e birleştirildi; yazma kapısı varsayılan kapalı, üretimde panel salt okunur.** Karar: [ADR-0018](docs/decisions/0018-yerel-ebeveyn-politika-yonetimi.md).

- **Güvenilir ebeveyn kimlik doğrulaması yok.** Yazma yolu DEV kapısıdır: agent `--dev-parent-policy` ile başlatıldıysa, agent klasöründeki yalnız yöneticinin yazabildiği istek dosyası (`kindora-parent-policy-request.json`) kabul edilir. Varsayılan kapalı; kapalıyken panel salt okunur. Üretimde açılmaz.
- **IPC'de yazma komutu yok:** `GET_POLICY`, `PREVIEW_POLICY` salt okunur. Önizleme agent'ın P1.F değerlendirmesidir; arayüzde politika motoru yok.
- **Depo:** ayrı `kindora-policy.db` (yönetilen politika + denetim kaydı). `kindora.db` şeması ve verisi değişmedi; geçiş yok.
- **Uygulama:** `crates/policy-admin` — tekrar koruması, `base_revision` çakışması, P1.F doğrulaması, tek işlemde kayıt; her hatada önceki politika sürer.
- **Masaüstü:** `kindora-desktop --parent` → `src-tauri/src/parent.rs`, `src/ParentApp.vue`, `src/parent/`. Kaydetme iyimser değil: "Uygulandı" yalnız agent'ın sonucuyla. Çocuk arayüzünde yazma yolu yok.
- **CI:** `windows-p2a` (`ci/p2a-parent-policy.ps1`) ilk tur FAIL (test betiği), ikinci PASS; regresyon 20 / 20 PASS. Ayrıntı: [TASK-013](docs/tasks.md).
- **NOT RUN:** panelin Kaydet düğmesiyle Windows'ta uçtan uca kayıt, panelin Windows görünümü, Lenovo.

**TASK-012 (P1.F): yerel süre politikaları `main`'de (`77f95fd`).** [ADR-0017](docs/decisions/0017-yerel-sure-politikasi-motoru.md): 7 günlük çizelge (`schedule.rs`), saf değerlendirme (`evaluate.rs`), `GET_SCREEN_TIME` yanıtında `evaluation`; sonuç `DISPLAY_ONLY` — kısıtlama motoruna çağrı yok; şema değişmedi; çocuk arayüzünde tek kart. Saati ileri almak yeni hak açar (bilinen sınır). Windows'ta gece yarısı / saat dilimi / yaz saati ve kartın görünümü NOT RUN.

**TASK-010 (P1.E): E.7 (masaüstünde salt okunur kısıtlama durumu) kodlandı, test edildi ve `main`'e birleştirildi; Windows'ta görünüm ve Lenovo NOT RUN.** E.6B.1 ve E.6B.2 nihai PASS **değildir** (Lenovo'da operatör bildirimi var, açık senaryolar NOT RUN; kullanıcı kararıyla E.7'nin ön koşulu yapılmadı). E.6B.3 başlamadı. Plan: [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md); karar: [ADR-0016](docs/decisions/0016-yerel-kindora-kisitlamasi-poc.md) (§13 zaman, §14 SQLite v2, §15 DEV dosyası, §16 agent entegrasyonu, §17 salt okunur IPC, §18 ekran yaşam döngüsü, §19 ayrı ekran süreci, §20 agent kimliği, §21 birlikte donma, §22 watchdog güvenilirliği, §23 tam boyutlu pencere ve kabul kapısı, §24 monitör başına pencere, DPI, birleştirme ve paket, §25 masaüstü gösterimi).

- **E.0 / E.1 / E.2:** tamam.
- **E.5A:** `crates/windows-agent/src/restriction.rs` — **varsayılan kapalı**, yalnız `--dev-restriction` (DEV/CI). `Restricted` agent'ın **iç durumudur**; tekrar oynatma koruması, dönem kimliği, v1 → v2 yalnız doğrulanmış yedekle (ADR-0016 §16).
- **E.5B:** salt okunur `GET_RESTRICTION` — uygulama/kaldırma komutu **yok**; durumlar `DISABLED` · `FREE` · `RESTRICTED` · `UNAVAILABLE` · `UNSUPPORTED` (ADR-0016 §17).
- **E.6A:** `crates/windows-session/src/surface/` — `RestrictionSurface`, **varsayılan kapalı**. CI kabulü: `1f6890b`'de 11 iş akışı PASS.
- **E.6B.0:** ekran ayrı süreçte — `surface/{supervisor,process}.rs`. Yalnız `kindora-helper activity --dev-restriction-surface` (DEV/CI).
  - `activity` **pencere oluşturmaz**; `RESTRICTED` kanıtı varken `kindora-helper surface` başlatır, kalp atışıyla izler, sonlandırır (kanıt kaybı 5 sn, kalp atışı 3 sn, UI takılması 3 sn). Gözetmen ölürse Job Object, donarsa ekran süreci 5 sn'de kendisi çıkar.
- **E.6B.0A:** ekran rolleri agent sunucusunu doğrular — `ipc-protocol/src/transport/server_identity.rs`.
  - Üç katman: boru sahibi `LocalService`; SCM'de `KindoraAgentDev` çalışıyor (LocalService, kendi süreci, helper klasöründeki agent dosyası); sunucu PID'i = servis PID'i. Doğrulanamayan sunucuya sorgu gönderilmez → ekran yok.
- **E.6B.0B (OBS-016):** ekran sürecinin UI iş parçacığı dosya sistemine dokunmaz ve kayıt yazılırken tutulan kilidi beklemez (`surface/win32.rs`).
  - DEV takılma dosyalarını yalnız `surface-dev-flags` iş parçacığı okur (bayrak yoksa başlatılmaz). "UI yaşı" = ileti döngüsünün canlılığı. Eşikler (UI 3 sn, kalp atışı 3 sn, kanıt 5 sn) değişmedi.
  - Gerçek takılma ve yanlış pozitif ayrı testlerde: `surface_window.rs`, `ci/p1e6b0b-watchdog.ps1` (`windows-p1e6b0b`).
  - Birlikte donma: A seçeneği **koşullu onaylandı** (§21.5) — E.6B.1'de kurtarma yollarının gerçek kanıtı zorunlu; `TOPMOST` için geçerli değil.
- **E.6B.1 (yalnız DEV/CI):** `kindora-helper activity --dev-restriction-surface --dev-surface-full-size` → ekran süreci birincil monitörün çalışma alanını kaplayan pencere gösterir.
  - `TOPMOST` değil, odak almaz, başlık çubuğu + kapatma düğmesi; kanca / girdi engelleme / oturum kilidi yok. **Kullanım kısıtlaması sağlamaz.** Bayraksız: normal boyutlu pencere; varsayılan kurulumda hiçbiri etkin değil.
  - Geçici Türkçe çocuk dostu metin (`render_full`); nihai Filiz tasarımı değil. Eşikler ve mimari değişmedi.
  - Birlikte donmada pencere kalır; CI'da ölçülen kurtarma: başka pencere üste gelir, süreçlerden birini sonlandırmak pencereyi kaldırır. Hayalet pencere **oluşmadı** (NOTE-014).
- **E.6B.2 (yalnız DEV/CI, varsayılan kapalı):** `--dev-surface-all-monitors` → etkin her monitörün çalışma alanına ayrı pencere (`surface/layout.rs` kurallar, `surface/win32.rs` Win32).
  - Pencere kümesi tek "ekran": gözetmen protokolü ve eşikler değişmedi; biri kapatılınca hepsi kapanır; kanıt kaybında hepsi kalkar. Düzen değişince (`WM_DISPLAYCHANGE` / `WM_SETTINGCHANGE` / `WM_DPICHANGED` + 2 sn yoklama) süreç yeniden başlamadan yeniden yerleşir.
  - Ekran süreci Per-Monitor v2 DPI farkında (E.6B.1 kiplerini de etkiler; [NOTE-015](docs/solutions.md)). `TOPMOST`, kanca, girdi engelleme, odak alma yok.
  - CI'da ikinci monitör ve DPI **benzetimdir** (`--dev-surface-display-file`; [NOTE-016](docs/solutions.md)); gerçek çalışma alanı ve çözünürlük değişikliği ölçüldü.
- **E.7:** masaüstü köprünün taşıdığı `restriction` alanını salt okunur gösterir (ADR-0016 §25); kart P1.F'de tek karta dönüştü. Kayıt: `event=restriction_view …`; uçtan uca `windows-p1e7`.
- **Lenovo (operatör bildirimi, E.6B.2 paketi; [plan §2B](docs/plans/p1e6b1-lenovo-kabul.md)):** iki monitörde ayrı pencere, %125 + %100, Alt+Tab / Ctrl+Shift+Esc / Ctrl+Alt+Del, X ile iki pencere, DEV serbest bırakma ve süre sonu, Win+P ile ekran kaldırma / ekleme başarılı; M-09…M-13, birlikte donma, gerçek oturum kapatma NOT RUN. Satır düzeyinde kanıt yok.
- **Lenovo (operatör bildirimi, E.6B.1 ikilileri; [plan §2A](docs/plans/p1e6b1-lenovo-kabul.md)):** Windows 11 Pro 26H2; 2560×1600 @%125 + 1920×1080 @%100; kurulum, v1 → v2 geçişi, L1/L2 temel testleri ve fiziksel Alt+Tab / Ctrl+Shift+Esc / Ctrl+Alt+Del / X / serbest bırakma başarılı; birlikte donma, gerçek oturum kapatma ve bazı kurtarma senaryoları NOT RUN → E.6B.1 nihai PASS değil.
- **Lenovo araçları ve paket:** `packaging/p1e6b1-lenovo/` (envanter, soğuk yedek, DEV aç/kapat, geri yükleme) + `packaging/p1e6b2/README-TEST-TR.md` (güncelleme, M-01…M-13, geri dönüş). Paket `Kindora-P1E6B2-Windows-x64`: `windows-p1e6b2-package`, karmalar ve bağlantı [TASK-010](docs/tasks.md). Güncelleme yeni geçiş yapmaz; şema v2 verisi CI'da korunarak sınandı (sentetik).
- **Başlamadı (her biri ayrı onay):** E.6B.3 (`TOPMOST`), E.8+. Kapılar: ADR-0016 §19.11, §23.7, §24.9.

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
- **Masaüstü (P1.F ile):** tek kartta bağlantı, bugünkü kullanım, kalan hak, sıradaki mola, izinli saatler, etkin mola; hepsi agent verisi.
- **IPC:** altı komut (`PING`, `GET_STATUS`, `HEALTH_CHECK`, `REPORT_ACTIVITY`, `GET_SCREEN_TIME`, `GET_RESTRICTION`). Kural veya kısıtlama değiştiren komut yok.
- **Masaüstü:** arka plan helper'ını başlatmaz/durdurmaz; kısıtlamayı değiştiremez.
- **Kapsam dışı:** kilit, engelleme, program kapatma, uzaktan kontrol, ebeveyn yetkilendirmesi, Supabase, Flutter.
- **Ortam:** macOS 27 arm64, Rust 1.94 (workspace 1.89), Node 24 (`~/.nvm`). Windows: GitHub `windows-2022`.

## Son doğrulamalar

- **macOS:** `cargo fmt --check`, clippy (workspace + SQLite'sız crate'ler için Windows hedefi), `cargo test --workspace` PASS.
- **Windows CI:** sonuçlar ve çalıştırma bağlantıları [TASK-010](docs/tasks.md) içinde (E.6B.0: `windows-p1e6b0` gerçek ayrı süreç, pencere ve LocalService agent'ıyla 18 senaryo; regresyon p1a–p1d, p1e1, p1e3, p1e4, p1e5a, p1e5b, p1e6a, bug012). `main` `f77dd32`: 12 iş akışının hepsi PASS. `main` `0f5ce3e` (yalnız belge): 11 PASS, 1 FAIL (`windows-p1e5a`, test kusuru BUG-014). E.6B.0A: `main` `3d88b2f` ve `4612622` 13 / 13 PASS; dayanıklılık 1 FAIL (OBS-016), 2 PASS. E.6B.0B: `main` `423c57b` 14 / 14 PASS, dayanıklılık 3 / 3 PASS. E.6B.1: `main` `d93cada` 15 / 15 PASS, tam boyut dayanıklılık 3 / 3 PASS. E.6B.2 (dal `wp-e6b2` `3a75369`): `windows-p1e6b2` ilk deneme FAIL (test kusuru), ikinci PASS; regresyon 15 / 15 PASS; çoklu monitör dayanıklılık 3 / 3 PASS. Birleştirme (2026-12-24): macOS PASS; `main` `e3fd393` regresyon 17 / 17 PASS, paket iş akışı FAIL (test kusuru); `2ca45a1` 18 / 18 PASS E.7 (dal `wp-e7`, 2026-12-25): macOS PASS (Vitest 94, masaüstü Rust 19); `windows-p1e7` `f5a0b00` FAIL (test betiği kusuru), `dcd3349` PASS; regresyon 18 / 18 PASS; `main` `ed1b2f5` 19 / 19 PASS (yeni paket dahil); P1.F (dal `wp-f`): `windows-p1f` 2 FAIL (test betiği) + 1 PASS, regresyon 19 / 19 PASS — her aşama TASK-010'da ayrı blokta.

## Çalıştırılmamış testler

- P1.D isteğe bağlı: D-11 (uyku), D-12 (kullanıcı değiştirme) — NOT RUN.
- Hiçbir aşamada doğrulanmayanlar: Windows Home, %125/%150 ölçek, standart kullanıcı hesabı.
- E.4: Lenovo'daki `C:\Program Files\KindoraDev` sahipliği/DACL'i; ayrı standart hesapla deneme (CI'da kısıtlı belirteçle taklit edildi) — NOT RUN.
- E.5A: Lenovo kurulumu ve gerçek veritabanında geçiş; gerçek uyku/yeniden başlatma sırasında kısıtlama; güç kesintisinde yedek/geçiş — NOT RUN.
- E.6A / E.6B.0: Lenovo; Zamanlanmış Görev ile başlatılan helper'da ekran süreci; çoklu monitör; %125/%150; gözetmen ve ekran sürecinin birlikte donması; oturum kilidi/uyku/kullanıcı değiştirme sırasında ekran; 60 dakikadan uzun çalıştırma — NOT RUN.
- **E.6B.2:** ikinci fiziksel monitör, tak-çıkar, ana ekran değişimi, gerçek %125 / %150 ölçekte çizim, gerçek görev çubuğu taşıma / otomatik gizleme, çok pencereli birlikte donma, Lenovo — NOT RUN (CI'da benzetim). Paket: Lenovo'da kurulum, E.6B.1 ikililerinin üzerine güncelleme, gerçek veritabanı, M-01…M-13 — NOT RUN.
- **E.6B.1 gerçek konsol kurtarma kabulü:** Ctrl+Alt+Del / güvenli masaüstü, fiziksel Alt+Tab, Görev Yöneticisi'nin kişi tarafından kullanımı, oturum kapatma, birlikte donmada kişinin kurtarması, fareyle kapatma düğmesi — NOT RUN. Ayrıca: Lenovo, çoklu monitör, %125/%150, otomatik gizlenen görev çubuğu, tam ekran uygulamalar — NOT RUN.
- E.6B.0B: OBS-016 olayının yeniden üretimi; kayıt yazımının UI iş parçacığında bloke olması; 60 dakikadan uzun tek çalıştırma — NOT RUN.
- E.6B.0A: standart (yükseltilmemiş) hesapta kimlik doğrulaması; gerçek servis çalışırken başka LocalService sürecinin boruyu tutması (yalnız birim testi); hayalet pencere davranışı — NOT RUN.
- E.5B: Lenovo'da `GET_RESTRICTION`; gerçek uyku/uyanma sırasında bayat anlık görüntü — NOT RUN.
- **E.7:** Windows'ta kartın görünümü (metin, yerleşim, %125 / %150), Lenovo, standart kullanıcı hesabı, uyku / kilit sırasında gösterim — NOT RUN (CI durumu kayıt üzerinden doğrular, görüntüyü değil).

## Açık kararlar ve riskler

- **Yönetici hesap:** servis, görev ve dosyalar değiştirilebilir; tespit edilir, engellenmez (ADR-0012).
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

1. **Sonraki ürün geliştirme aşaması kullanıcıdan gelir.** Olası adımlar (her biri ayrı karar): güvenilir ebeveyn kimlik doğrulaması ve yetkili yazma kapısı (ADR-0008 / ADR-0018 §1), politika sonucunun kısıtlama motoruna bağlanması (ADR-0017 §6). `--dev-parent-policy` üretimde açılmaz.
2. Açık kalan gerçek cihaz senaryoları (E.6B.1: birlikte donma, gerçek oturum kapatma; E.6B.2: M-09…M-13) — NOT RUN olarak açık duruyor. E.6B.3'e başlanmaz.
3. İsteğe bağlı kararlar: OBS-015 etiket semantiği (E.2); UI iş parçacığındaki geçiş kayıtları (§22.5).
4. Uzak geçici dallar `p1e1-obs011`, `wp-a-bug012`, `wp-b-p1e4`, `wp-e5a-agent`, `wp-e5b`, `wp-obs013`, `wp-e6a`, `wp-obs014`, `wp-obs014-fix`, `wp-e6b0`, `wp-e6b0a`, `wp-e6b0a-r2`, `wp-e6b0a-final`, `wp-e6b0b`, `wp-e6b1`, `wp-lenovo-l0`, `wp-e6b2`, `wp-e7`, `wp-f`, `wp-p2a` duruyor (önceki kanıtlar); silinmesi kullanıcı kararı.

## İlgili belgeler

[AGENTS.md](AGENTS.md) · [docs/architecture.md](docs/architecture.md) · [docs/tasks.md](docs/tasks.md) · [docs/decisions/](docs/decisions/README.md) · [docs/background/p1d-background-helper.md](docs/background/p1d-background-helper.md) · [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md) · [docs/screen-time/p1c-screen-time.md](docs/screen-time/p1c-screen-time.md) · [docs/solutions.md](docs/solutions.md)
