# P1.E.6B.1 — Lenovo DEV kabul planı (gerçek konsol kurtarma kabulü)

> Durum: **Gate L0 hazırlığı sürüyor.** Lenovo'da henüz hiçbir şey çalıştırılmadı, kurulmadı, değiştirilmedi.
> Bağlam: [ADR-0016 §23.7](../decisions/0016-yerel-kindora-kisitlamasi-poc.md) — teknik CI kabulü PASS, gerçek konsol kurtarma kabulü **NOT RUN**.
> Bu belge plan ve sonuç tablosudur; kurallar [AGENTS.md](../../AGENTS.md) içindedir.

## 1. Yetki ve sınırlar

- Yetki (kullanıcı, 2026-12-23): gerçek Lenovo cihazında kontrollü DEV kabul çalışmasının hazırlanması; güvenli ön koşullar sağlandığında **gözetimli** test.
- Kullanıcının oturumunu, veri dosyalarını veya kurulumunu değiştiren **her adımdan hemen önce** açık onay alınır (§4 onay noktaları). Gözetimsiz kurulum ve otomatik test başlatma yoktur.
- Geliştirme makinesinden (macOS) Lenovo'ya erişim **yoktur**: Lenovo'daki bütün komutları operatör (kullanıcı) çalıştırır ve çıktıyı bildirir. Bu belgedeki sonuçlar operatör raporuna dayanır.
- Yapılmayacaklar: `TOPMOST`, Windows oturum kilidi, kanca / girdi engelleme, otomatik günlük limit kısıtlaması, yeni prerelease, üretim dağıtımı, E.6B.2 / E.6B.3, kullanım verisinin silinmesi, `uninstall-kindora-test.ps1 -DeleteData`.

## 2. Doğrulanmış bilgiler ve varsayımlar

**Depodan doğrulandı (2026-12-23, `e4e15ed`):**

| Konu | Değer | Kaynak |
|---|---|---|
| Servis adı / hesabı | `KindoraAgentDev`, `NT AUTHORITY\LocalService` | [install-kindora-test.ps1](../../packaging/p1d/install-kindora-test.ps1) |
| Kurulum klasörü | `C:\Program Files\KindoraDev` | aynı |
| Helper görevi | `\Kindora\SessionHelper-<SID>`; eylem `conhost.exe --headless "…\kindora-helper.exe" activity --launch logon-task`; yalnız `-EnableHelperAutostart` ile kurulur | aynı |
| Veritabanı | `C:\Windows\ServiceProfiles\LocalService\AppData\Local\Kindora\kindora.db` (+ `-wal`, `-shm`) | `screen-time/src/store.rs` |
| Agent kaydı | `C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp\kindora-agent-dev.log` | `windows-agent/src/service.rs` |
| Helper kaydı | `%LOCALAPPDATA%\Kindora\helper\activity.log` | [status-kindora-test.ps1](../../packaging/p1d/status-kindora-test.ps1) |
| Agent DEV bayrakları | servis `binPath` sonuna `--dev-restriction` (+ yalnız geçiş için `--dev-restriction-migrate`) | `windows-agent/src/restriction.rs` |
| Helper DEV bayrakları | `kindora-helper activity --dev-restriction-surface` (+ L2'de `--dev-surface-full-size`) | `windows-session/src/main.rs` |
| DEV dosyası | `C:\Program Files\KindoraDev\kindora-dev-restriction.json`; `apply` süresi 1…1800 sn; yoklama 5 sn | ADR-0016 §15.1, §16.5 |
| Otomatik günlük limit kısıtlaması | kodda **yok** | ADR-0016 §16.5 |
| Kurulum betiği davranışı | görevi/helper'ı/servisi durdurur, ikilileri değiştirir, `binPath`'i **bayraksız** `service` yapar, veriye dokunmaz | install betiği |
| Kaldırma betiği davranışı | görev, süreçler, servis, program klasörü silinir; veri **korunur** (`-DeleteData` + `SIL` yazılmadıkça) | [uninstall-kindora-test.ps1](../../packaging/p1d/uninstall-kindora-test.ps1) |
| Teknik CI | `main` `e4e15ed`: 15 / 15 iş akışı `success` (`gh run list --commit` ile yeniden doğrulandı) | GitHub Actions |

**Teslim paketi (prerelease değildir):** `windows-p1d` [çalıştırma 51313979040](https://github.com/mehmetakarim/Kindora/actions/runs/51313979040) artifact'ı `Kindora-P1D-Windows-x64` (commit `e4e15ed`, 2027-01-22'ye kadar saklanır; indirmek GitHub oturumu ister).

| Dosya | SHA-256 |
|---|---|
| `Kindora-P1D-Windows-x64.zip` | `eebe8fb5a61d9f875a6079c5c99571c33b352ac205a96f51e54f1aa8999e8903` |
| `kindora-agent.exe` | `1576484082c39cf032149e45660623c55adb3283ccb758c889b896793d34570b` |
| `kindora-helper.exe` | `9ac7db98da402821d21ae371c6a2b6a82ba8d6ce3d190ef2da1bcef3367290de` |
| `kindora-desktop.exe` | `e43ef79ea920413f52569fb2c44d5ea94a3aa9146ce31e0be4d93ca676614445` |

**Varsayım (Lenovo'da envanterle doğrulanacak; doğrulanana kadar hiçbir adım buna dayanmaz):**

- Lenovo'da hâlâ `p1d-windows-test.1` kurulu, veritabanı şema v1, helper görevi kurulu.
- Hesap yönetici (UAC'li), tek monitör, %100 ölçek.
- `C:\Program Files\KindoraDev` sahibi güvenilen bir kimlik (Administrators / SYSTEM). CI çalıştırıcısında böyleydi; Lenovo'da **hiç ölçülmedi**.

**İlk kez gerçek cihazda sınanacak, sonucu bilinmeyen noktalar:**

- Yükseltilmemiş helper'da agent kimlik doğrulaması (SCM sorgusu, boru sahibi). Başarısızlık yönü güvenlidir: ekran hiç açılmaz → L1 "pencere açılır" FAIL olur, test durur.
- Gerçek veritabanında v1 → v2 geçişi.
- Zamanlanmış Görev'in elle başlatılan helper ile etkileşimi (tek örnek kuralı).

## 3. Gate L0 — hazırlık

### 3.1 Envanter (salt okunur)

Betik: [inventory-kindora-lenovo.ps1](../../packaging/p1e6b1-lenovo/inventory-kindora-lenovo.ps1). Hiçbir dosya yazmaz, hiçbir servis / görev / süreç başlatmaz veya durdurmaz; veritabanını SQLite ile açmaz (yalnız ilk 100 baytı tam paylaşımla okur, [NOTE-012](../solutions.md)). Hesap adı, bilgisayar adı ve SID'in orta kısmı çıktıda maskelenir; kullanım toplamları yalnız `-ShowUsageTotals` ile yazılır.

İki kez çalıştırılır (kendini yükseltmez):

1. Normal PowerShell — yükseltilmemiş helper'ın gördüğü.
2. Yönetici PowerShell — veri klasörü, şema sürümü, agent kaydı.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\inventory-kindora-lenovo.ps1
```

Topladıkları: Windows sürümü/build; hesap türü; konsol oturumu ve kimliği; servis adı/hesabı/durumu/`binPath`; görev yapılandırması; kurulu dosyaların sürümü ve SHA-256'sı; şema sürümü; kurulum klasörü sahibi ve ACL'i; çalışan Kindora süreçleri; monitör sayısı / çözünürlük / DPI; IPC üzerinden agent durumu.

**Durum: NOT RUN** (operatör çalıştıracak). Envanter sonucu gelmeden §3.2–§3.4 kesinleşmez ve DEV kurulumuna geçilmez.

### 3.2 Yedekleme (Y-1 ve Y-2)

Betik: [backup-kindora-lenovo.ps1](../../packaging/p1e6b1-lenovo/backup-kindora-lenovo.ps1) — **onay O-2 olmadan çalıştırılmaz.**

İki bağımsız katman:

| Katman | Nasıl | Doğrulama | Sınır |
|---|---|---|---|
| **Y-1 soğuk kopya** (geçişten önce, betikle) | Servis durdurulur → `kindora.db`, `-wal`, `-shm` bayt bayt `C:\KindoraDevBackup\<UTC zaman>\data\` klasörüne kopyalanır (yalnız Administrators / SYSTEM okur) → servis çalışıyorduysa yeniden başlatılır | Kaynak = kopya SHA-256; SQLite başlığı; `MANIFEST.txt` ile yeniden karma (`-Verify`); servis sonrası `persistent=true` | Lenovo'da SQLite aracı yok: `integrity_check` bu katmanda **çalıştırılamaz**. Kopya cihazdan çıkarılmaz (çocuğa ait kullanım verisi) |
| **Y-2 agent yedeği** (geçiş anında, otomatik) | `--dev-restriction-migrate` ile agent `VACUUM INTO` yedeği alır: `kindora.db.pre-v2-<zaman>.bak` | Agent: `integrity_check`, şema 1, kaynakla içerik karması eşitliği; kayıtta `DB_BACKUP_CREATED … content_hash=…` ardından `DB_MIGRATED from=1 to=2` | Yedek doğrulanamazsa geçiş **başlamaz**, özellik kapalı kalır (ADR-0016 §16.4) |

Y-1 ayrıca şunları kaydeder: kurulu dosyaların kopyası (`program\`), `sc.exe qc` / `qfailure` çıktısı, `\Kindora\` görev XML'leri.

```powershell
# Yönetici PowerShell. "YEDEK" yazarak onaylanır; yazılmazsa hiçbir şey değişmez.
powershell -NoProfile -ExecutionPolicy Bypass -File .\backup-kindora-lenovo.ps1
# Var olan bir yedeği yeniden doğrulamak (salt okunur):
powershell -NoProfile -ExecutionPolicy Bypass -File .\backup-kindora-lenovo.ps1 -Verify 'C:\KindoraDevBackup\<zaman>'
```

- Servisin durması ölçümü kısa süre keser (belirsiz süre aktif sayılmaz; ADR-0014).
- Çıkış kodları: 0 tamam · 1 hata · 2 onaylanmadı · 3 yedeklenecek veritabanı yok.

### 3.3 DEV hazırlığı ve geri dönüş

Betikler: [dev-mode-kindora-lenovo.ps1](../../packaging/p1e6b1-lenovo/dev-mode-kindora-lenovo.ps1) (O-4, G-A) ve [restore-kindora-lenovo.ps1](../../packaging/p1e6b1-lenovo/restore-kindora-lenovo.ps1) (G-C). Hiçbiri kısıtlama **uygulamaz** (DEV denetim dosyasını yazmaz) ve veritabanını SQLite ile açmaz.

**DEV özelliğini açma (`-Enable`)** şu koşulların **hepsi** sağlanmadıkça reddeder ve hiçbir şeyi değiştirmez:

- `-BackupDir` ile verilen Y-1 yedeği `MANIFEST.txt` ile doğrulanıyor ve 24 saatten yeni;
- kurulu agent `--dev-restriction` bayrağını tanıyor (eski P1.D ikilisi reddedilir);
- kurulum klasörü ve agent dosyası P1.E.4 sahip / ACL ön denetimini geçiyor (asıl denetim agent'ındır);
- klasörde DEV denetim dosyası yok;
- şema v2, ya da v1 ve `-AllowMigration` açıkça verilmiş.

Sonra: `binPath`'e `--dev-restriction` eklenir; yalnız v1 veritabanında tek başlangıç için `--dev-restriction-migrate` de eklenir ve geçişten sonra **kaldırılır**. Özellik açılmazsa (`RESTRICTION_ENABLED` yok) bayraklar geri alınır.

```powershell
# Durum (salt okunur):
powershell -NoProfile -ExecutionPolicy Bypass -File .\dev-mode-kindora-lenovo.ps1 -Status
# Açma — "DEV" yazarak onaylanır. -AllowMigration yalnız şema v1 ise ve O-4 verildiyse:
powershell -NoProfile -ExecutionPolicy Bypass -File .\dev-mode-kindora-lenovo.ps1 -Enable -BackupDir 'C:\KindoraDevBackup\<zaman>' -AllowMigration
# Kapatma (G-A) — "KAPAT" yazarak onaylanır:
powershell -NoProfile -ExecutionPolicy Bypass -File .\dev-mode-kindora-lenovo.ps1 -Disable
```

| Düzey | Ne zaman | Nasıl | Veri |
|---|---|---|---|
| **G-A bayrakları kaldır** (olağan bitiş) | Her test oturumunun sonunda ve herhangi bir FAIL'de | `dev-mode-kindora-lenovo.ps1 -Disable`: DEV dosyası silinir, DEV bayraklı helper durdurulur, `binPath` bayraksız olur, servis yeniden başlar, varsa görev helper'ı yeniden başlatır | Dokunulmaz. Yeni agent v2 dosyada kalıcı ölçer |
| **G-B kurulumu yenile** | G-A işe yaramazsa | Aynı paketle `install-kindora-test.ps1` (bayrakları kendisi sıfırlar) | Dokunulmaz |
| **G-C tam geri dönüş** | Yalnız kullanıcı isterse (**ayrı onay**) | `restore-kindora-lenovo.ps1 -BackupDir <Y-1> [-RestoreProgram]` — `GERIYUKLE` yazarak onaylanır: güncel veritabanı `C:\KindoraDevBackup\replaced-<zaman>\` altına **kopyalanıp doğrulanır** (silinmez), yedek mevcut dosyanın **üzerine** yazılır (sahip ve izinler korunur; NOTE-012), `-wal`/`-shm` yedektekiyle değişir | Yedekten sonra kaydedilen süre canlı dosyada kalmaz; `replaced-…` kopyasında durur |

- Yayımlanmış P1.D ikilisi v2 dosyada yalnız bellek içi çalışır (ADR-0016 §16.4); bu yüzden olağan geri dönüş G-A'dır.
- İşaret (`request_id`) kalıcı yükselir; testlerde kimlik olarak Unix saniyesi kullanılır (her zaman artar).

### 3.4 Kurtarma yolları (her testten önce operatöre hatırlatılır)

Adlar depodan doğrulandı; Lenovo'daki karşılıkları envanterle teyit edilecek. Sıra en hafiften en ağıra:

1. Penceredeki **X** düğmesi (fare).
2. **Alt+Tab** / **Win+D** — başka pencereye geçiş.
3. **Ctrl+Shift+Esc** → Görev Yöneticisi → `kindora-helper.exe` süreçlerini sonlandır.
4. Yükseltilmemiş PowerShell: `taskkill /F /IM kindora-helper.exe`
5. Yönetici PowerShell: `sc.exe stop KindoraAgentDev` (kanıt kaybı → ekran kalkar) veya `Remove-Item 'C:\Program Files\KindoraDev\kindora-dev-restriction.json'` (≤ ~5 sn yoklama).
6. **Ctrl+Alt+Del** → Görev Yöneticisi / Oturumu kapat (son çare; kaydedilmemiş iş kapatılmış olmalı).

Ek olarak her testten **önce** zaman sınırlı bir dış temizleyici başlatılır (ayrı PowerShell süreci; N dakika sonra kurulum klasöründen başlamış bütün `kindora-helper.exe` süreçlerini sonlandırır). CI'daki `Start-SafetyNet` ile aynı fikir; kurtarma yalnız ekranın kendi watchdog'una veya hayalet pencereye dayanmaz. Kısıtlama süresi ayrıca agent'ta sınırlıdır (L1: 60–120 sn).

Test başlamadan önce açık tutulacaklar: bir yönetici PowerShell (5. yol hazır yazılmış) ve Görev Yöneticisi.

### 3.5 Ön koşul denetim listesi

| # | Ön koşul | Durum |
|---|---|---|
| P-1 | `HEAD` = `origin/main` = `e4e15ed`; 15 / 15 CI PASS | **PASS** (2026-12-23) |
| P-2 | Envanter iki kipte alındı ve incelendi | NOT RUN |
| P-3 | Hesap türü, konsol oturumu, tek monitör teyit edildi | NOT RUN |
| P-4 | Yedek / DEV / geri dönüş betikleri Windows CI'da doğrulandı | NOT RUN (dal push'u onay ister) |
| P-5 | Y-1 soğuk kopya alındı, karmalar eşit | NOT RUN (O-2) |
| P-6 | Geri dönüş adımları bu belgede ve CI'da doğrulanmış | Taslak |
| P-7 | Kurulum klasörü sahibi / ACL'i P1.E.4 modeliyle uyumlu | NOT RUN (envanter) |
| P-8 | Paket SHA-256'ları Lenovo'da eşleşti | NOT RUN |
| P-9 | Kaydedilmemiş kullanıcı işi yok; masaüstü uygulaması kapalı | Her oturumda operatör |

## 4. Onay noktaları

Her biri ayrı, açık kullanıcı onayı ister; biri diğerini kapsamaz.

| # | Adım | Neyi değiştirir |
|---|---|---|
| O-1 | Doğrulama betiklerini geçici dalda Windows CI'da çalıştırmak | Uzak depoya geçici dal (`main` değil) |
| O-2 | Y-1 soğuk kopya | Servis kısa süre durur; `C:\KindoraDevBackup` oluşur |
| O-3 | `e4e15ed` ikililerinin kurulması | `C:\Program Files\KindoraDev` ikilileri, servis yeniden başlar |
| O-4 | `--dev-restriction` (+ gerekiyorsa tek seferlik `--dev-restriction-migrate`) | Servis `binPath`; v1 ise veritabanı **v2'ye geçer** (geri alınamaz; dönüş yalnız yedekle) |
| O-5 | L1 her test: helper'ın DEV bayrağıyla başlatılması ve kısa kısıtlama | Görev helper'ı durur, elle başlatılan helper çalışır; ekranda pencere |
| O-6 | L2 (tam boyut) | Yalnız L1 PASS sonrası |
| O-7 | L3 (birlikte donma) | Yalnız L1 + L2 sonuçları incelendikten sonra |
| O-8 | §8 oturum / sistem testlerinin her biri | Oturum kapatma, uyku, yeniden başlatma |

## 5. Gate L1 — normal pencere (520 × 300)

Kısıtlama süresi 60–120 sn. Her testi operatör başlatır ve izler. Sonuç sütunu operatör raporuyla doldurulur; ölçümler helper ve agent kayıtlarından alınır.

| # | Senaryo | Beklenen | Sonuç | Ölçüm / kanıt |
|---|---|---|---|---|
| L1-01 | Helper `--dev-restriction-surface` ile başlar; kısıtlama yokken | Pencere yok; kayıtta `agent_server_verified` | NOT RUN | |
| L1-02 | DEV `apply` (90 sn) | Pencere ≤ ~6 sn içinde açılır, odak çalmaz | NOT RUN | |
| L1-03 | Fareyle **X** | Pencere kapanır, süreçler ve ölçüm sürer | NOT RUN | |
| L1-04 | Fiziksel **Alt+Tab** | Başka programa geçilir, pencere arkada kalır | NOT RUN | |
| L1-05 | **Ctrl+Shift+Esc** | Görev Yöneticisi açılır, üstte kullanılabilir | NOT RUN | |
| L1-06 | **Ctrl+Alt+Del** | Güvenli masaüstü açılır; geri dönüşte pencere durumu tutarlı | NOT RUN | |
| L1-07 | DEV `release` | Pencere ≤ ~6 sn içinde kalkar | NOT RUN | |
| L1-08 | Süre dolması | Pencere süre bitiminde kalkar (`expired` / `hard_deadline`, OBS-015) | NOT RUN | |
| L1-09 | Agent durur (`sc.exe stop`) | Pencere fail-open kalkar (eşik: kanıt kaybı 5 sn) | NOT RUN | |
| L1-10 | Kullanım süresi | Test boyunca ölçüm sürer; toplam azalmaz | NOT RUN | |
| L1-11 | G-A geri dönüş | Bayraksız duruma dönülür; görev helper'ı çalışır; ölçüm kalıcı | NOT RUN | |

Herhangi bir kurtarma yolu çalışmazsa test durdurulur, **FAIL** yazılır, G-A uygulanır.

## 6. Gate L2 — tam boyutlu pencere

Yalnız L1 PASS ve O-6 sonrası. Helper: `activity --dev-restriction-surface --dev-surface-full-size`.

| # | Senaryo | Beklenen | Sonuç | Ölçüm / kanıt |
|---|---|---|---|---|
| L2-01 | Yerleşim | Pencere birincil monitörün çalışma alanına eşit (envanterdeki `work_area`); görev çubuğu görünür | NOT RUN | |
| L2-02 | `TOPMOST` değil | Başka pencere üste getirilebilir; kayıtta `size=full` | NOT RUN | |
| L2-03 | Fiziksel klavye/fareyle başka programa geçiş | Alt+Tab ve görev çubuğu tıklaması çalışır | NOT RUN | |
| L2-04 | Görev Yöneticisi | Açılır ve üstte kullanılabilir | NOT RUN | |
| L2-05 | Ctrl+Alt+Del | Güvenli masaüstüne ulaşılır | NOT RUN | |
| L2-06 | Gerçek kapatma düğmesi | X ile kapanır | NOT RUN | |
| L2-07 | DEV `release` | Kalkar | NOT RUN | |
| L2-08 | Süre dolması | Kalkar | NOT RUN | |
| L2-09 | Agent durması | Fail-open kalkar | NOT RUN | |
| L2-10 | Helper sonlandırma (Görev Yöneticisi / `taskkill`) | Pencere kalkar (Job Object) | NOT RUN | |
| L2-11 | Kullanım süresi devamlılığı | Ölçüm sürer | NOT RUN | |

## 7. Gate L3 — birlikte donma

En riskli senaryo; **otomatik kapanma garantisi yoktur** (ADR-0016 §21). Yalnız L1 ve L2'nin kurtarma sonuçları incelendikten ve O-7 verildikten sonra, kısa kısıtlamada, operatör cihaz başındayken.

- Aracı (iki süreci askıya alan betik) L2'den **sonra** hazırlanır; askı süresi sınırlı olur ve betik kendisi geri alır. Dış temizleyici ayrıca çalışır.
- Ölçülecekler: pencere kalıyor mu; Alt+Tab, Görev Yöneticisi, Ctrl+Alt+Del çalışıyor mu; süreçlerden biri sonlandırılınca pencere kalkıyor mu; hayalet pencere oluşuyor mu ([NOTE-014](../solutions.md)).
- L1 / L2'de en az iki bağımsız kurtarma yolu (Görev Yöneticisi ve `taskkill`) PASS değilse bu test **yapılmaz** ve NOT RUN yazılır.

Durum: **NOT RUN.**

## 8. Oturum ve sistem testleri

Her biri ayrı onay (O-8) ve ayrı ön koşul ister. Kaydedilmemiş iş kapatılmadan hiçbiri yapılmaz. Yapılmayan test **NOT RUN** kalır.

| # | Senaryo | Sonuç |
|---|---|---|
| S-01 | Oturumu kapatıp yeniden açma | NOT RUN |
| S-02 | Kullanıcı değiştirme | NOT RUN |
| S-03 | Win+L ve kilidi açma | NOT RUN |
| S-04 | Uyku / uyanma | NOT RUN |
| S-05 | Agent yeniden başlatma | NOT RUN |
| S-06 | Windows yeniden başlatma | NOT RUN |

## 9. Kabul ölçütleri

- **Teknik kabul:** mevcut CI testleri PASS kalır (bu çalışmada ürün kodu değişmez).
- **Gerçek konsol kabulü** — doğrudan insan kullanımıyla: Ctrl+Alt+Del, Alt+Tab, Görev Yöneticisi, fareyle kapatma, yönetici DEV release, süre dolması, fail-open, verilerin korunması, güvenli geri dönüş. CI'daki API benzetimi bunların yerine konmaz.
- Birlikte donma kurtarması ayrıca değerlendirilir.
- OBS-016'nın tarihsel kök nedeni bu çalışmayla kanıtlanmış sayılmaz.
