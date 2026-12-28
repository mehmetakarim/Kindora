# Kindora — Mimari

> Son güncelleme: 2026-10-28 (Europe/Istanbul) · TASK-004 (P1.A)
> Ürün gereksinimlerinin ayrıntılı kaynağı: [KINDORA_PROJECT_CONTEXT.md](../design/KINDORA_PROJECT_CONTEXT.md) (§4–§12). Bu belge içeriği kopyalamaz; özetler ve gerçek durumu kaydeder.

Bu belge iki bölümdür: **A. Onaylanmış hedef mimari** (plan; uygulanmadı) ve **B. Mevcut uygulama durumu** (proje dosyalarından doğrulanan gerçek).

---

## A. Onaylanmış hedef mimari (planlandı — henüz uygulanmadı)

```text
Ebeveyn masaüstü (Tauri+Vue) ─┐
Ebeveyn mobil (Flutter)  ─────┴─► Supabase (Auth, Postgres+RLS, Edge Functions, Realtime)
                                        │ yetkilendirilmiş, kalıcı komut kaydı + receipt
                                        ▼
                  Çocuk Windows PC: Tauri UI + Filiz widget ◄─IPC─► Oturum yardımcısı ◄─IPC─► Rust Windows Service
                                                                                  └─ policy engine + SQLite + web filtre adaptörü
```

Temel ilke: ebeveyn arayüzleri yönetim istemcisidir; kısıtlamalar **çocuğun cihazında** uygulanır. Ayrıntı: [context §4](../design/KINDORA_PROJECT_CONTEXT.md#4-sistem-bütününde-mimari).

### A.1 Çocuk Windows uygulaması — Tauri 2 + Vue 3 + TypeScript + Bootstrap 6

- **Sorumluluk:** Sunum: kalan süre, mola akışı, ek süre/site talebi, rozetler, Filiz widget'ı (Compact / Expanded / Mascot Only), eşleştirme ekranı. Politika değerlerini değiştiremez.
- **İletişim:** Yerel IPC ile oturum yardımcısı/servis; talepler servis üzerinden Supabase'e.
- **Güvenlik sınırı:** Tauri komut yüzeyi en dar yetki setiyle; frontend komutu otomatik OS ayrıcalığına dönüşmez. Always-on-top güvenlik sınırı değildir. UI kapatılsa da denetim sürer.
- **Planlanan bileşenler:** Vue Router, Pinia, `Kd*` bileşen kütüphanesi ([components.md](../design/design_handoff_kindora/components.md)), WebView2 kabuğu.
- **Doğrulama gereken:** Bootstrap 6 kararlılığı ([ADR-0005](decisions/0005-bootstrap-6-hedef.md)); çerçevesiz/şeffaf/always-on-top widget; tam ekranda gizlenme; widget klavye odağı; %125/%150 DPI; çoklu monitör (GATE D).

### A.2 Ebeveyn masaüstü uygulaması — Tauri 2 + Vue 3 + TypeScript + Bootstrap 6

- **Sorumluluk:** Dashboard, cihazlar/eşleştirme, ekran süresi ve haftalık program, web kuralları, izin talepleri, raporlar, etkinlik geçmişi, ayarlar. Kanonik tasarım: Phase 5 + Dark varyant.
- **İletişim:** Yalnızca Supabase (Auth + Edge Functions + Realtime/okuma). Çocuk cihazıyla doğrudan konuşmaz.
- **Güvenlik sınırı:** İstemci rol göstergesi yetki değildir; yetki sunucu tarafında (RLS + Edge Functions). Gizli anahtar gömülmez.
- **Planlanan bileşenler:** `useDeviceStore`, `useCommandStore` (7 durumlu komut modeli), `useRequestStore`, `useScheduleStore`, `useWebRulesStore`, `useUiStore` (tasarım önerisi).
- **Doğrulama gereken:** 1280×800 @%150 desteği (açık karar), gerçek WebView2 ölçekleme testi, komut ACK/timeout/idempotency (GATE B, D).

### A.3 Ebeveyn mobil uygulaması — Flutter (Android/iOS) — MVP kapsamında

- **Sorumluluk:** Oturum açma, aile/çocuk seçimi, cihaz durumu, Kindora kilidi uygula/kaldır, mola, ek süre, talepleri onay/ret, bildirimler, işlem geçmişi.
- **İletişim:** Masaüstü ebeveynle **aynı** Supabase yetki modeli, komut şeması ve durum makinesi. Push (FCM/APNs) gerekebilir; Realtime arka planda push garantisi değildir.
- **Güvenlik sınırı:** Push içeriğinde hassas çocuk verisi yok; bildirime tıklayınca sunucudan yenilenir.
- **Planlanan bileşenler:** Tema referansı [kindora_theme.dart](../design/design_handoff_kindora/flutter/kindora_theme.dart); durum yönetimi seçilmedi (Riverpod/Bloc).
- **Doğrulama gereken:** Push sağlayıcısı, mağaza/imzalama gereklilikleri, gerçek cihazda Auth + komut akışı (GATE E). Ayrıca bkz. [ADR-0003](decisions/0003-flutter-ebeveyn-mobil-mvp.md).

### A.4 Windows arka plan servisi — Rust (servis + oturum yardımcısı)

- **Sorumluluk:** Açılışta çalışma, yerel policy engine, SQLite, komut/durum senkronizasyonu, web filtre adaptörü yönetimi, denetim kayıtları. Oturum yardımcısı: kullanıcı oturumuna bağlı işlemler (ör. `LockWorkStation()`), UI ile IPC.
- **İletişim:** Supabase ile kimliği doğrulanmış cihaz oturumu; UI ile yalnızca izinli IPC mesajları.
- **Güvenlik sınırı:** Beyaz listedeki komut tipleri; keyfi komut yürütme yok; aynı `command_id` bir kez uygulanır. Kurtarılamaz kilit yok.
- **Planlanan bileşenler (öneri):** `windows-agent`, `windows-session`, `policy-engine`, `network-filter` crate'leri ([context §15](../design/KINDORA_PROJECT_CONTEXT.md#15-önerilen-monorepo-organizasyonu-henüz-oluşturulmuş-değil)).
- **Doğrulama gereken:** GATE A — standart hesap yetkileri, servis/oturum başlatma, Alt+Tab/Görev Yöneticisi karşısında kısıtlama, uyku/saat değişimi, güvenli kaldırma/kurtarma. Bkz. [ADR-0001](decisions/0001-kindora-kullanim-kilidi-ana-kontrol.md).

### A.5 Merkezi backend — Supabase

- **Sorumluluk:** Auth, aile/tenant modeli, politika sürümleri, komutlar + receipt'ler, izin talepleri, kullanım özetleri, audit.
- **İletişim:** Ebeveyn istemcileri → Edge Functions (kritik komutlar); Realtime cihazı uyandırır, kesin durum kalıcı kayıt + ACK ile.
- **Güvenlik sınırı:** Her tabloda RLS; aile izolasyonu testleri zorunlu; `service_role` istemcide yok; hız sınırlaması.
- **Planlanan bileşenler:** Taslak varlıklar [context §10.2](../design/KINDORA_PROJECT_CONTEXT.md#102-kavramsal-veri-modeli--taslak-nihai-şema-değil) (nihai şema değil).
- **Doğrulama gereken:** GATE B; bölge ve kota politikası belirlenmedi. Bkz. [ADR-0002](decisions/0002-supabase-sqlite-gorev-ayrimi.md).

### A.6 Yerel veri ve çevrimdışı kurallar — SQLite

- **Sorumluluk:** Son geçerli politika kopyası, süre sayaçları, işlenmiş komut kimlikleri, bekleyen senkron olayları, cihaz konfigürasyonu.
- **İletişim:** Yalnızca Rust servis erişir; UI veriyi IPC ile okur.
- **Güvenlik sınırı:** Dosya ACL'i; sırlar düz metin değil; eski politika yeni sürümü ezmez.
- **Doğrulama gereken:** Monoton zaman + duvar saati, uyku/yeniden başlatma, bozuk DB kurtarma (GATE A).
- **P1.C (kodlandı):** kullanım süresi, günlük özet, son geçerli politika, mola durumu ve yaşam döngüsü olayları ([ADR-0014](decisions/0014-yerel-kullanim-suresi-motoru.md), [p1c-screen-time.md](screen-time/p1c-screen-time.md)). Komut kimlikleri ve senkron olayları henüz yok.

### A.7 Web filtreleme

Hedef: tarayıcıdan bağımsız **alan adı** düzeyi. Yöntem seçilmedi (hosts / DNS / WFP / eklenti). DNS temelli yaklaşım context'te "aday" olarak geçer. GATE C ile doğrulanacak. Ayrıntı: [context §12](../design/KINDORA_PROJECT_CONTEXT.md#12-tarayıcıdan-bağımsız-web-sitesi-kontrolü).

### A.8 Phase T0 bulguları (T0 dokümantasyonu kabul edildi; ADR-0006…0010 önerileri **kabul edilmedi**, hiçbiri uygulanmadı)

Ayrıntı ve kaynaklar: [docs/feasibility/](feasibility/README.md). Hiçbiri Windows/Supabase üzerinde test edilmedi.

- **Kilit güvenlik sınırı:** Kindora kilidi "caydırıcı kısıtlama + kurcalama tespiti ve tepkisi" olarak konumlanır; Ctrl+Alt+Del, UAC secure desktop, yönetici erişimi kapsam dışıdır ([T0-A](feasibility/T0-A-kindora-lock.md)).
- **Helper sonlandırılabilir:** Çocuk kimliğiyle çalışan helper aynı kullanıcı tarafından kapatılabilir [Çıkarım]; servisin helper'ı kendisinin başlatması `WTSQueryUserToken` → LocalSystem gerektirir, ancak Run anahtarı / logon görevi gibi yöntemler gerektirmez. Model seçimi PoC sonrası ([ADR-0006](decisions/0006-agent-surec-ve-hesap-modeli.md), Önerildi).
- **Assigned Access** Windows Home'da yok → ana yöntem olamaz.
- **IPC:** oturum başına, açık DACL'li named pipe ([ADR-0007](decisions/0007-servis-helper-ipc-named-pipe.md), Önerildi).
- **Bulut:** cihaz başına kimlik + tek kullanımlık eşleştirme kodu ([ADR-0008](decisions/0008-cihaz-kimligi-ve-eslestirme.md); yerine [ADR-0019](decisions/0019-bulut-hesabi-aile-ve-cihaz-eslestirme.md)); kalıcı komut tablosu, Realtime yalnız uyandırma ([ADR-0009](decisions/0009-kalici-komut-kuyrugu-realtime-uyandirma.md)); Free plan 1 hafta hareketsizlikte duraklar ([T0-C](feasibility/T0-C-supabase-architecture.md)).
- **Çevrimdışı:** monoton saatle kullanım ölçümü, "son ebeveyn kuralı" politikası, kurtarılamaz kilit yok ([T0-D](feasibility/T0-D-offline-policy.md)).
- **İstemciler:** JSON Schema tek kaynak sözleşme ([ADR-0010](decisions/0010-paylasilan-sozlesme-json-schema.md)); çocuk UI Supabase'e doğrudan bağlanmaz ([T0-E](feasibility/T0-E-client-integration.md)).
- **Bootstrap 6:** `6.0.0-alpha.1` (8 Eki 2026, resmi); token dosyası v6 Sass modüllerine uyarlanmalı ([ADR-0005](decisions/0005-bootstrap-6-hedef.md)).
- **Windows destek önerisi:** Windows 11 birincil, Windows 10 22H2 ESU süresince ikincil ([T0-B §6](feasibility/T0-B-windows-agent.md)).

---

## B. Mevcut uygulama durumu (2026-10-27 itibarıyla doğrulandı)

| Unsur | Durum |
|---|---|
| Git deposu | **Mevcut** — branch `main`, ilk commit `64a05ac` (2026-10-28) |
| Uzak depo | `origin` → `https://github.com/mehmetakarim/Kindora.git` (**public**); `main` = `64a05ac` push edildi |
| `.gitignore` | Mevcut — Node/Vue, Rust/Tauri, Flutter, Supabase sırları, SQLite, IDE/OS, log/cache kuralları |
| `.claude/settings.json` | Mevcut — yalnızca AI attribution kapatma ayarları (uygulama yapılandırması değil) |
| `crates/` (Rust workspace) | **Kodlandı — P1.A prototipi** (2026-10-28): `ipc-protocol`, `agent-core`, `windows-agent` (`kindora-agent`), `windows-session` (`kindora-helper`). Yalnız `PING`/`GET_STATUS`/`HEALTH_CHECK`; kilit/politika/bulut yok. macOS'ta ve GitHub-hosted Windows Server 2022'de (konsol + gerçek LocalService servisi) test edildi; **gerçek Windows 11 cihaz kabulü bekliyor**. Agent servis hesabı `NT AUTHORITY\LocalService`; helper kendi süreç DACL'ine LocalService için yalnız `PROCESS_QUERY_LIMITED_INFORMATION` ekler, böylece agent exe yolunu işletim sisteminden doğrulayabilir ([BUG-003](solutions.md)). Kindora mevcut Windows hesabında çalışır, ayrı çocuk hesabı zorunlu değildir ([ADR-0012](decisions/0012-mevcut-windows-hesabinda-calisma.md)). Ayrıntı: [p1a-windows-agent.md](agent/p1a-windows-agent.md) |
| `crates/screen-time` | **Kodlandı — P1.C** (2026-10-29): kullanım süresi motoru (aktif/boşta/kilitli/uyku/bilinmeyen, monoton saat), gün/saat değişikliği, mola durumu, DEV politika doğrulaması, SQLite (`rusqlite` 0.41.1 gömülü) migration ve kurtarma. Agent'ta 1 sn döngüyle çalışır; helper `GetLastInputInfo` ile `REPORT_ACTIVITY` gönderir; masaüstü `GET_SCREEN_TIME` verisini gösterir. **Kilit/engelleme yok.** macOS ve Windows CI'da test edildi; **Lenovo temel kullanım süresi kabulü PASS** (2026-10-30). Ayrıntı: [p1c-screen-time.md](screen-time/p1c-screen-time.md), [ADR-0014](decisions/0014-yerel-kullanim-suresi-motoru.md) |
| `crates/restriction` | **Kodlandı — P1.E.2** (2026-12-07): Kindora kısıtlamasının saf durum makinesi ve zaman modeli (10 dk varsayılan, 30 dk mutlak sınır, fail-open, çalışma dönemi kimliği, katı kayıt biçimi). Platform API'si, ekran, SQLite ve IPC yok; **agent'a bağlı değil, hiçbir kısıtlama etkin değil**. Benzetimli saatle test edildi (22 test); Windows davranışı NOT RUN. Ayrıntı: [ADR-0016 §13](decisions/0016-yerel-kindora-kisitlamasi-poc.md) |
| `crates/restriction-store` | **Kodlandı — P1.E.3** (2026-12-07): kısıtlama kaydı için SQLite şema v2 adaptörü. v1 → v2 geçişi yalnız `restriction_state` tablosunu ekler (tek transaction, idempotent, v1 tabloları değişmez). `load`/`save`/`clear`, kalıcılık hatalarında serbest bırakma. **Agent kullanmıyor**: agent deposu v1'de, gerçek veritabanları yükseltilmedi. Eski P1.D depo kodu v2 dosyayı değiştirmeden bellek içi çalışır. Ayrıntı: [ADR-0016 §14](decisions/0016-yerel-kindora-kisitlamasi-poc.md) |
| `crates/restriction-control` | **Kodlandı — P1.E.4** (2026-12-08): DEV denetim dosyası `kindora-dev-restriction.json` için katı ayrıştırıcı (boyut sınırı, yinelenen/bilinmeyen alan, sürüm, işlem, süre sınırları) ve Windows dosya güveni (sahip + DACL izin listesi, yeniden ayrıştırma noktası / sabit bağlantı reddi, gerçek yol eşitliği, paylaşım kilidiyle aynı tanıtıcıdan okuma). **Agent kullanmıyor**: dosya izlenmiyor, IPC komutu yok, hiçbir kısıtlama etkin değil. macOS (saf testler) ve Windows CI'da (gerçek NTFS + kısıtlı belirteç + LocalService) test edildi; Lenovo NOT RUN. Yönetici hesabı bu korumayı aşar (ADR-0012). Ayrıntı: [ADR-0016 §15](decisions/0016-yerel-kindora-kisitlamasi-poc.md) |
| Agent kısıtlama durumu (P1.E.5A) | **Kodlandı — P1.E.5A** (2026-12-08): `crates/windows-agent/src/restriction.rs`. **Varsayılan kapalı**; yalnız `--dev-restriction` DEV/CI bayrağıyla açılır. Açıkken agent, kısıtlama **durumunu** (yalnız iç durum: ekran, kilit, engelleme ve IPC komutu yok) kendi klasöründeki güvenli DEV dosyasından yönetir: süreç başına rastgele çalışma dönemi kimliği, kalıcı yüksek su işaretiyle tekrar oynatma koruması, 5 sn yoklama, fail-open. v1 → v2 geçişi yalnız `--dev-restriction-migrate` ile ve doğrulanmış `VACUUM INTO` yedeğinden sonra yapılır. macOS ve Windows CI'da (gerçek LocalService servisi) test edildi; Lenovo NOT RUN, gerçek veritabanı yükseltilmedi. Ayrıntı: [ADR-0016 §16](decisions/0016-yerel-kindora-kisitlamasi-poc.md) |
| Salt okunur kısıtlama IPC'si (P1.E.5B) | **Kodlandı — P1.E.5B** (2026-12-08): `GET_RESTRICTION` (`crates/ipc-protocol`, `crates/agent-core`), agent'ın motor döngüsünde yayımladığı anlık görüntü (`crates/windows-agent/src/screen_time.rs`), helper sorgusu ve köprü anlık görüntüsündeki isteğe bağlı `restriction` alanı (`crates/windows-session`). Durumlar: `DISABLED` / `FREE` / `RESTRICTED` / `UNAVAILABLE` / `UNSUPPORTED`. **Yalnız okuma:** kısıtlama uygulayan veya kaldıran komut yok; helper yetkilendirmesi, pipe güvenliği ve LocalService hesabı değişmedi; ekran, kilit ve masaüstü gösterimi yok. Eski (P1.D) agent'la uyumlu (`UNSUPPORTED`). macOS ve Windows CI'da (gerçek LocalService servisi) test edildi; Lenovo NOT RUN. Ayrıntı: [ADR-0016 §17](decisions/0016-yerel-kindora-kisitlamasi-poc.md) |
| Kısıtlama ekranı yaşam döngüsü (P1.E.6A) | **Kodlandı — P1.E.6A** (2026-12-08): `crates/windows-session/src/surface/` (`RestrictionSurface`). **Varsayılan kapalı**; yalnız `kindora-helper activity --dev-restriction-surface` (DEV/CI) ile. Agent `RESTRICTED` bildirdiğinde **normal boyutlu bir tanılama penceresi** gösterir: tam ekran değil, en üstte değil, odak almaz, girdi engellemez, kapatılabilir. Görünürlük yalnız taze ve doğrulanmış anlık görüntüye dayanır; agent yok / bağlantı koptu / `UNAVAILABLE` / `UNSUPPORTED` / bayat veya bozuk yanıt / dönem değişikliği pencereyi kaldırır. IPC ayrı iş parçacığında; kilitsiz watchdog, UI takılırsa süreci sonlandırarak pencereyi kaldırır. **Kullanım kısıtlaması sağlamaz;** tam ekran davranışı (E.6B) yok. macOS (model) ve Windows CI'da (gerçek pencere, gerçek LocalService agent'ı) test edildi; Lenovo NOT RUN. Ayrıntı: [ADR-0016 §18](decisions/0016-yerel-kindora-kisitlamasi-poc.md) |
| Ayrı ekran süreci ve dış gözetmen (P1.E.6B.0) | **Kodlandı — P1.E.6B.0** (2026-12-08): `crates/windows-session/src/surface/{supervisor,process}.rs`. `kindora-helper activity --dev-restriction-surface` artık **pencere oluşturmaz**; `RESTRICTED` kanıtı varken ayrı bir `kindora-helper surface` süreci başlatır, kalp atışıyla izler ve kanıt kaybolunca / süreç donunca / UI yanıt vermeyince **sonlandırır**. Ekran süreci yalnız agent'ı okur ve bir tanılama penceresi gösterir (hâlâ normal boyutlu; tam ekran ve `TOPMOST` yok). Sahiplik süreç tanıtıcısı ve `KILL_ON_JOB_CLOSE` Job Object iledir; denetim kanalında pencereyi gösteren komut yoktur. Ekran süreci sonlansa da etkinlik raporlaması sürer. **Sağlanmayan:** gözetmen ve ekran süreci birlikte donarsa pencere kalır. Agent, IPC ve helper yetkilendirmesi değişmedi. macOS (karar mantığı, sahte süreç) ve Windows CI'da (gerçek süreç, gerçek LocalService agent'ı) test edildi; Lenovo NOT RUN. Ayrıntı: [ADR-0016 §19](decisions/0016-yerel-kindora-kisitlamasi-poc.md) |
| Agent sunucu kimliği doğrulaması (P1.E.6B.0A) | **Kodlandı — P1.E.6B.0A** (2026-12-09): `crates/ipc-protocol/src/transport/server_identity.rs` (saf karar) ve `windows_pipe.rs` (olgular). Helper'ın **ekran rolleri** (gözetmen ve ekran süreci) her yeni bağlantıda sunucuyu doğrular: boru sahibi `LocalService`; SCM'de `KindoraAgentDev` çalışıyor, kendi sürecinde, `LocalService` hesabıyla ve helper klasöründeki `kindora-agent.exe` ile kayıtlı; sunucu PID'i servis PID'i. Doğrulanamayan sunucuya sorgu gönderilmez; ekran açılmaz (fail-open). Etkinlik raporlaması, köprü ve tanılama komutları doğrulama yapmaz (ekran açamazlar). Agent, protokol, boru DACL'i ve servis kurulumu değişmedi. Yönetici yetkili saldırgana karşı garanti yoktur. Tasarım ve sınırlar: [ADR-0016 §20](decisions/0016-yerel-kindora-kisitlamasi-poc.md); birlikte donma kararı §21. |
| Watchdog güvenilirliği (P1.E.6B.0B) | **Kodlandı — P1.E.6B.0B** (2026-12-09, OBS-016): ekran sürecinin UI iş parçacığı dosya sistemine dokunmaz (DEV takılma bayraklarını yalnız `surface-dev-flags` iş parçacığı okur; bayrak yoksa başlatılmaz) ve kayıt yazılırken tutulan bir kilidi beklemez. "UI yaşı" ileti döngüsünün canlılığıdır; zamanlayıcı adımlarının dağılımı ve kalp atışı aralıkları kaydedilir. Eşikler (UI 3 sn, kalp atışı 3 sn, kanıt 5 sn) değişmedi. Ayrıntı: [ADR-0016 §22](decisions/0016-yerel-kindora-kisitlamasi-poc.md). Windows CI'da test edildi (`windows-p1e6b0b`); Lenovo NOT RUN. |
| Monitör başına pencere ve DPI (P1.E.6B.2) | **Kodlandı — P1.E.6B.2** (2026-12-23), **yalnız DEV/CI; 2026-12-24'te `main`'e birleştirildi, varsayılan kapalı**: `--dev-surface-all-monitors` bayrağıyla ekran süreci etkin her monitörün çalışma alanına ayrı bir pencere açar. Yerleşim kuralları platformdan bağımsız `surface/layout.rs` içindedir (hedefler, oluştur → taşı → yok et planı, DPI ölçekleme); `surface/win32.rs` monitörleri `EnumDisplayMonitors` / `GetMonitorInfoW` / `GetDpiForMonitor` ile okur ve `WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE`, `WM_DPICHANGED` iletilerinde süreci yeniden başlatmadan yeniden yerleştirir. Pencere kümesi tek "ekran"dır: gözetmen protokolü, kalp atışı ve eşikler değişmedi; biri kapatılınca hepsi kapanır. Süreç Per-Monitor v2 DPI farkındadır. `TOPMOST`, kanca, girdi engelleme, oturum kilidi, odak alma yoktur. **Kullanım kısıtlaması sağlamaz.** Windows CI'da tek sanal ekranda, monitör **benzetimiyle** test edildi (`windows-p1e6b2`); gerçek çoklu monitör, gerçek ölçek ve Lenovo **NOT RUN**. Ayrıntı: [ADR-0016 §24](decisions/0016-yerel-kindora-kisitlamasi-poc.md). |
| Tam boyutlu kısıtlama görünümü (P1.E.6B.1) | **Kodlandı — P1.E.6B.1** (2026-12-23), **yalnız DEV/CI**: `--dev-surface-full-size` bayrağıyla ekran süreci, birincil monitörün çalışma alanını kaplayan bir pencere gösterir (`surface/win32.rs`, metin `surface/mod.rs::render_full`). `TOPMOST` değildir, odak almaz, başlık çubuğu ve kapatma düğmesi vardır; kanca, girdi engelleme, oturum kilidi yoktur. Bayrak yoksa normal boyutlu pencere korunur; varsayılan kurulumda hiçbiri etkin değildir. **Kullanım kısıtlaması sağlamaz.** Windows CI'da test edildi (`windows-p1e6b1`); gerçek konsol kurtarma kabulü ve Lenovo **NOT RUN**. Ayrıntı: [ADR-0016 §23](decisions/0016-yerel-kindora-kisitlamasi-poc.md). |
| Arka plan ölçümü (P1.D) | **Kodlandı — P1.D** (2026-10-30): `kindora-helper activity` masaüstünden bağımsız arka plan raporlayıcısıdır (oturum başına tek örnek, kayıt dosyası, `WM_ENDSESSION`). Agent aynı anda tek raporlayıcı kabul eder (bağlantı kimliğine bağlı kiralama; arka plan > köprü). Kullanıcı başına Zamanlanmış Görev ile oturum açılışında başlar (`LeastPrivilege`, açık onayla kurulur). DEV kurulum/kaldırma/durum betikleri: `packaging/p1d/`. **Lenovo Acceptance PASS** (D-01…D-10, 2026-10-31; geliştirme/test kabulü, üretim yayını değil). Ayrıntı: [p1d-background-helper.md](background/p1d-background-helper.md), [ADR-0015](decisions/0015-bagimsiz-session-helper-ve-oturum-acilisi.md) |
| `apps/desktop/` | **Kodlandı — P1.B, P1.C ile genişletildi**: Tauri 2 + Vue 3 + TS strict + Bootstrap 5.3.8 (tasarım token'larıyla). Agent'a doğrudan bağlanmaz; yanındaki `kindora-helper.exe`'yi `bridge` modunda stdio ile kullanır ([ADR-0013](decisions/0013-masaustu-kabugu-helper-koprusu.md)). P1.B **Lenovo GUI kabulü PASS** (2026-10-29). P1.C: Ana görünüm (Filiz, bugünkü kullanım, kalan süre, sıradaki mola, bildirimler) ve Teknik tanılama sekmesi. Ayrıntı: [p1b-desktop-shell.md](desktop/p1b-desktop-shell.md), [p1c-screen-time.md](screen-time/p1c-screen-time.md) |
| Masaüstü kısıtlama durumu (P1.E.7) | **Kodlandı — P1.E.7** (2026-12-25, dal `wp-e7`): `apps/desktop/src-tauri/src/view.rs` (`RestrictionView`, köprü yanıtının doğrulanması), `src/agent/validate.ts` (olay yüklerinin çalışma zamanı doğrulaması), `src/agent/presentation.ts` (`kindoraStatus`, `restrictionCountdown`), `src/components/KindoraStatusCard.vue`. Mevcut `GET_RESTRICTION` / `GET_SCREEN_TIME` köprü verisini gösterir: bağlantı, bugünkü kullanım, etkin / boşta, `DISABLED` / `FREE` / `RESTRICTED` / `UNAVAILABLE` / `UNSUPPORTED`, kalan mola süresi. **Yalnız okuma:** yeni IPC komutu, köprü isteği, Tauri komutu veya yazma yolu yok; kısıtlama ekranı masaüstünde yeniden oluşturulmadı (bağımsız `kindora-helper surface` süreci sürer). Bağlantı yokken veri gösterilmez; kalan süre agent'ın son anlık görüntüsüne dayanır. macOS (Vitest, Rust) ve Windows CI'da (gerçek LocalService agent'ı + gerçek pencere, `windows-p1e7`) test edildi; Windows'ta görünüm ve Lenovo NOT RUN. Ayrıntı: [ADR-0016 §25](decisions/0016-yerel-kindora-kisitlamasi-poc.md) |
| Yerel süre politikaları (P1.F) | **Kodlandı — P1.F** (2026-12-25; `main` `77f95fd`), [ADR-0017](decisions/0017-yerel-sure-politikasi-motoru.md): `crates/screen-time/src/schedule.rs` (haftalık çizelge: güne göre limit ve izinli saatler), `policy.rs` (DEV dosyasında isteğe bağlı `weekday_limit_secs` / `weekend_limit_secs` / `allowed_hours` / `schedule`; kanonik kayıt), `evaluate.rs` (saf politika sonucu: `ALLOWED` / `BREAK_TIME` / `DAILY_LIMIT_REACHED` / `OUTSIDE_ALLOWED_HOURS`, `degraded` kodları, uygulanmayan `enforcement_advice`), `engine.rs` (güne göre limit, `POLICY_VERDICT` olayı), `day.rs` (`starting_day`: saat geri + yeniden başlatma). IPC: `GET_SCREEN_TIME` yanıtında isteğe bağlı `evaluation` (`ipc_protocol::PolicyEvaluation`); yeni komut yok, protokol sürümü aynı. **SQLite şeması değişmedi** (çizelge `policy_state.policy_json` içinde). **Sonuç yalnız hesaplanır ve gösterilir (`DISPLAY_ONLY`); kısıtlama motoruna çağrı yoktur.** Masaüstü: `KindoraStatusCard.vue` tek kart (kullanım, kalan hak, sıradaki mola, izinli saatler, etkin mola); `TodayCard.vue` ve `BreakCard.vue` kaldırıldı; `view.rs` + `validate.ts` değerlendirmeyi doğrular (`policy_problem`). CI: [windows-p1f.yml](../.github/workflows/windows-p1f.yml), [ci/p1f-local-policy.ps1](../ci/p1f-local-policy.ps1). Sonuçlar: [TASK-012](tasks.md) |
| Yerel ebeveyn paneli (P2.A) | **Kodlandı — P2.A** (2026-12-25; `main` `58fd578`), [ADR-0018](decisions/0018-yerel-ebeveyn-politika-yonetimi.md): `crates/policy-admin` (yeni: `request.rs` istek dosyası, `store.rs` **ayrı** `kindora-policy.db` — yönetilen politika + denetim kaydı, `manager.rs` tekrar koruması / sürüm çakışması / P1.F doğrulaması / atomik kayıt), `crates/windows-agent/src/policy_admin.rs` (`--dev-parent-policy` kapısı, **varsayılan kapalı**; istek dosyası `restriction_control::load_bytes` güven denetimlerinden geçer), `crates/ipc-protocol/src/policy_admin.rs` (`PolicyRules`, salt okunur `GET_POLICY` / `PREVIEW_POLICY`; **yazma komutu yok**), `kindora-helper policy` / `policy-preview`. Masaüstü: `kindora-desktop --parent` → `src-tauri/src/parent.rs` (okuma, önizleme, istek dosyasını yazma), `src/ParentApp.vue` + `src/parent/` (taslak modeli, doğrulama, `useParentPolicy` kaydetme durum makinesi). Çocuk arayüzünde yazma yolu yok. **Ebeveyn kimlik doğrulaması değildir** (yönetici yazma izni); kurallar yine yalnız hesaplanır, kısıtlama uygulanmaz. Kullanım veritabanı şeması değişmedi. CI: [windows-p2a.yml](../.github/workflows/windows-p2a.yml), [ci/p2a-parent-policy.ps1](../ci/p2a-parent-policy.ps1). Sonuçlar: [TASK-013](tasks.md) |
| Bulut hesabı ve cihaz eşleştirme (P2.B) | **Kodlandı — P2.B** (2026-12-28, `main`; açık üretim engeli: yanlış aile sahiplenmesi), [ADR-0019](decisions/0019-bulut-hesabi-aile-ve-cihaz-eslestirme.md): `supabase/` (migration + RLS, `functions/device` imza doğrulama ucu, pgTAP ve uçtan uca testler), `crates/device-cloud` (imzalı istek, ayrı `kindora-cloud.db`, eşleştirme durum makinesi), `crates/windows-agent/src/cloud*` (ayar dosyası, HTTPS, CNG anahtarı; **varsayılan kapalı**), IPC `GET_PAIRING` / `START_PAIRING` / `CANCEL_PAIRING`. Masaüstü: çocukta `PairingCard.vue` (kod, QR, denetim sayısı), ebeveynde `ParentShell.vue` + `src/cloud/` + `components/cloud/` (hesap, aile, cihazlar). Sunucudan gelen hiçbir şey kural veya kısıtlama uygulamaz. **Barındırılan Supabase projesi yok**; testler yerel yığına karşıdır. CI: [cloud-p2b.yml](../.github/workflows/cloud-p2b.yml), [windows-p2b.yml](../.github/workflows/windows-p2b.yml). Sonuçlar: [TASK-014](tasks.md) |
| `packages/` | Henüz uygulanmadı |
| Paket/bağımlılık dosyaları | Kök `Cargo.toml` + `Cargo.lock` (serde, serde_json, ctrlc, libc[unix], windows-sys/windows-service[windows]). Masaüstü: `apps/desktop/package.json` + `package-lock.json` (kesin sürümler; Vue 3.5, Vite 8, TS 6, Vitest 5, Bootstrap 5.3.8, @tauri-apps 2.12), `apps/desktop/src-tauri/Cargo.toml` + `Cargo.lock` (tauri 2.12.5). `pubspec.yaml`: yok |
| Uygulama giriş noktaları | `crates/windows-agent/src/main.rs` (`console`/`service`), `crates/windows-session/src/main.rs` (`activity` [`run`]/`bridge`/`ping`/`status`/`health`/`screen-time`/`report-activity`/`idle`), `apps/desktop/src-tauri/src/main.rs` (Tauri). Flutter: yok |
| Veritabanı şemaları / migration'lar | Yerel SQLite şema v1 (`crates/screen-time/src/store.rs`, `PRAGMA user_version`) — agent'ın kullandığı tek şema. Şema v2 (`restriction_state`) `crates/restriction-store` içinde tanımlı ve testli; henüz hiçbir çalışan bileşen uygulamıyor. Supabase şeması: `supabase/migrations/` (P2.B; yalnız yerel yığında uygulandı). **P1.E.5A:** kullanım süresi deposu şema v2'yi de kalıcı açar (yalnız kendi v1 tablolarını kullanır; v3+ dosyaya yazılmaz). Agent v2'ye yalnız açık DEV bayrağıyla ve doğrulanmış yedekten sonra geçer; `restriction_state` satırının kayıt biçimi sürüm 2'dir (yüksek su işareti + çekirdek kaydı), SQL şeması değişmedi. |
| Test altyapısı / CI | `cargo test --workspace` (32 birim + 6 Unix-dev e2e + Windows'a özgü 9 test yalnız Windows'ta). CI: [windows-p1a.yml](../.github/workflows/windows-p1a.yml), [windows-p1b.yml](../.github/workflows/windows-p1b.yml), [windows-p1c.yml](../.github/workflows/windows-p1c.yml) (kullanım süresi bölümü `-ScreenTime`) ve [windows-p1d.yml](../.github/workflows/windows-p1d.yml) (paket betikleriyle arka plan helper'ı: [ci/p1d-background-e2e.ps1](../ci/p1d-background-e2e.ps1)) (GitHub-hosted `windows-2022`) + LocalService servis/köprü/masaüstü GUI duman betiği [ci/p1a-localservice-e2e.ps1](../ci/p1a-localservice-e2e.ps1) (Windows PowerShell 5.1). Ön yüz: Prettier, ESLint, vue-tsc, Vitest. Gerçek Windows 11 kabul testi değildir |
| Build / geliştirme / test komutları | Rust: [p1a-windows-agent.md §4](agent/p1a-windows-agent.md) (macOS'ta doğrulandı; servis kurulum/kaldırma komutları CI'da PowerShell 5.1 ile doğrulandı) |
| README.md (kök) | Yok |

**Gerçekte mevcut olanlar:**

- [design/KINDORA_PROJECT_CONTEXT.md](../design/KINDORA_PROJECT_CONTEXT.md) — ürün bağlamı v1.0.
- [design/design_handoff_kindora/](../design/design_handoff_kindora/README.md) — Claude Design teslimatı: README, components.md, `tokens/_kindora-tokens.scss`, `flutter/kindora_theme.dart` (referans tema kodu, derlenmiş bir uygulamanın parçası değil), `design_files/` altında 13 `.dc.html` prototip + destek JS dosyaları, `mascot_brief/` altında 2 `.dc.html`.
- Hafıza belgeleri: `AGENTS.md`, `CLAUDE.md`, `brain.md`, `docs/`.
- Depo altyapısı: `.gitignore`, `.claude/settings.json`.
- Phase T0 planlama belgeleri: [docs/feasibility/](feasibility/README.md) (yalnız doküman; uygulama kodu değil).

Proje 2026-10-28 itibarıyla tasarım, dokümantasyon ve **P1.A Rust prototipinden** oluşur. Prototipin gerçek yapısı:

```text
kindora-helper (kullanıcı oturumu) ──IPC v1──► kindora-agent (konsol / Windows servisi)
   windows-session crate                         windows-agent crate
          │                                          │
          └──────── ipc-protocol (mesaj, çerçeve, taşıma) ───┘
                                                     agent-core (yetkilendirme, işleyici, bağlantı döngüsü)
Taşıma: Windows → named pipe (kodlandı, çalıştırılmadı) · Unix → yalnız geliştirme socket'i (test edildi)
```

P1.C ile Usage Monitor, yerel politika doğrulaması ve Persistence (SQLite) **kodlandı** (kural kaynağı yalnız DEV test dosyası). Command Processor, Sync Client, ebeveyn yetkilendirmesi ve kısıtlama yüzeyi **henüz uygulanmadı**.
