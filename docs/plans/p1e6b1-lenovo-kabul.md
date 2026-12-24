# P1.E.6B.1 — Lenovo DEV kabul planı (gerçek konsol kurtarma kabulü)

> Durum (2026-12-24): **E.6B.1 gerçek konsol kabulü tamamlanmadı.** Operatör, Lenovo'da kurulum, v1 → v2 geçişi ve L1 / L2 temel testlerinin başarılı olduğunu özet olarak bildirdi (§2A); satır düzeyinde ölçümler iletilmedi, L3 ve §8 **NOT RUN**. Araçlar 2026-12-24'te `main`'e alındı.
> Aşağıdaki §3–§8 metni 2026-12-23 tarihli planı ve o günkü durumu **olduğu gibi** korur; sonradan gelen bildirim yalnız §2A'dadır.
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

- ~~Lenovo'da hâlâ `p1d-windows-test.1` kurulu~~ — **yanlış çıktı** (envanter, 2026-12-23): servis, süreç ve kurulum klasörü yok; yalnız veritabanı (şema v1, WAL) duruyor. O-3 bu yüzden güncelleme değil **yeni kurulum** olacak.
- Hesap yönetici (UAC'li), tek monitör, %100 ölçek.
- `C:\Program Files\KindoraDev` sahibi güvenilen bir kimlik (Administrators / SYSTEM). CI çalıştırıcısında böyleydi; Lenovo'da **hiç ölçülmedi**.

**İlk kez gerçek cihazda sınanacak, sonucu bilinmeyen noktalar:**

- Yükseltilmemiş helper'da agent kimlik doğrulaması (SCM sorgusu, boru sahibi). Başarısızlık yönü güvenlidir: ekran hiç açılmaz → L1 "pencere açılır" FAIL olur, test durur.
- Gerçek veritabanında v1 → v2 geçişi.
- Zamanlanmış Görev'in elle başlatılan helper ile etkileşimi (tek örnek kuralı).

## 2A. Operatör bildirimi (2026-12-23 / 24) — bu depodan doğrulanamaz

Kullanıcının (operatör) Lenovo'da yaptığını **özet olarak** bildirdikleri. Betik çıktıları, kayıt satırları ve ölçümler bu depoya iletilmedi; aşağıdaki tablolardaki satırlar bu yüzden tek tek güncellenmedi.

| Konu | Bildirilen | Bu belgedeki karşılığı |
|---|---|---|
| Sistem | Windows 11 Pro 26H2 | §3.1 |
| Ekranlar | Ana 2560×1600 @%125 (çalışma alanı 2560×1540); ikinci 1920×1080 @%100 (çalışma alanı 1920×1032) | §2'deki "tek monitör, %100" varsayımı **yanlış çıktı** |
| Kurulum ve servis | `e4e15ed` ikilileri kuruldu; LocalService agent çalışıyor | O-3 |
| Veritabanı | SQLite v1 → v2 geçişi başarılı | O-4, Y-2 |
| DEV kısıtlaması | Uygulandı ve kaldırıldı | L1-02, L1-07 |
| Pencereler | L1 normal pencere ve L2 tam boyut temel testleri başarılı | §5, §6 (satır ayrıntısı yok) |
| Fiziksel kurtarma | Alt+Tab, Ctrl+Shift+Esc, Ctrl+Alt+Del, X ile kapatma ve serbest bırakma başarılı | L1-03…L1-07 / L2-03…L2-07 (hangi pencere boyutunda yapıldığı belirtilmedi) |
| Yapılmayanlar | Birlikte donma, gerçek oturum kapatma ve diğer bazı kurtarma senaryoları | §7, §8: **NOT RUN** |

- Bu bildirim E.6B.1'i nihai PASS yapmaz (ADR-0016 §23.7 değişmedi).
- Bu sonuçlar DPI farkında **olmayan** E.6B.1 ikilileriyle alındı ([NOTE-015](../solutions.md)); E.6B.2 ikilileriyle %125 ekranda yeniden ölçülmelidir.
- Sonraki paket ve güncelleme / geri dönüş adımları: [packaging/p1e6b2/README-TEST-TR.md](../../packaging/p1e6b2/README-TEST-TR.md). Bu paketle yapılanların bildirimi: §2B.

## 2B. Operatör bildirimi — E.6B.2 paketi, iki monitör (2026-12-25'te iletildi) — bu depodan doğrulanamaz

Kullanıcı, `Kindora-P1E6B2-Windows-x64` paketiyle Lenovo'da yaptığını **özet olarak** bildirdi. Betik çıktıları, kayıt satırları, süreler ve hangi rehber satırının hangi adımla yapıldığı iletilmedi; [rehberdeki](../../packaging/p1e6b2/README-TEST-TR.md) M tablosuyla eşleştirme bu belgeyi yazanın yorumudur.

| Bildirilen | Rehberdeki karşılığı (yorum) |
|---|---|
| İki monitörde ayrı pencere | M-01 |
| %125 ve %100 DPI ile görüntüleme | M-02 |
| Alt+Tab, Ctrl+Shift+Esc, Ctrl+Alt+Del | M-03, M-04 |
| X ile iki pencerenin kapanması | M-05 |
| DEV serbest bırakma ve süre sonu | M-06, M-07 |
| Win+P ile ekranın kaldırılması ve tekrar eklenmesi | M-08'in yazılım yoluyla yapılanı (kablo çıkarma değil) |

- **Doğrulanmayanlar (bildirildiği gibi):** "M-09–M-13'ün tamamı doğrulanmadı" — hangilerinin yapıldığı belirtilmedi; beşi de **NOT RUN** sayılır (ana ekran / ölçek / çözünürlük değişimi, otomatik gizlenen görev çubuğu, servis durdurma, helper'ı sonlandırma, eski kipler).
- **NOT RUN (bildirildiği gibi):** birlikte donma, gerçek oturum kapatma. Ayrıca bildirilmeyenler: kablo ile tak-çıkar, tam ekran uygulamalar, kilit / uyku, güncellemenin veri üzerindeki etkisinin ölçümü.
- Bu bildirim E.6B.1'i (ADR-0016 §23.7) ve E.6B.2'yi (§24.9) nihai PASS **yapmaz**; satır düzeyinde kanıt yoktur.
- Kullanıcı kararı (2026-12-25): kalan testler sonraki ürün geliştirmesinin (P1.E.7) ön koşulu değildir; açık bırakıldı.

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

**Durum: Lenovo'da NOT RUN** (operatör çalıştıracak). Sentetik CI sonucu §3.6'da; yükseltilmemiş kabukta ve gerçek cihazda **sınanmadı**. Envanter sonucu gelmeden DEV kurulumuna geçilmez.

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

### 3.5 Betikler, SHA-256 ve aktarım

2026-12-24'ten beri `main`'de (önce geçici dal `wp-lenovo-l0`); dosyalar bayt bayt aynıdır ve `Kindora-P1E6B2-Windows-x64` paketine de konur (iş akışı eşitliği denetler). Yedek betiği `d574ca0` sürümüdür (servis kurulu değilken yedek; önceki karma `c1cc7157…` artık geçersiz); diğer üç betik `5a15e8a`'dan beri değişmedi. Dosyalar depoda LF satır sonuyla ve yalnız ASCII'dir; karmalar bu hâl içindir (GitHub'dan ham dosya olarak indirildiğinde aynıdır).

| Betik | Değiştirir mi | SHA-256 |
|---|---|---|
| `inventory-kindora-lenovo.ps1` | Hayır (salt okunur) | `3795593eb3e4f5495968394582e81cd4a41cdd202975f8509d318f301dad0c61` |
| `backup-kindora-lenovo.ps1` | Servis kuruluysa kısa süre durdurur; `C:\KindoraDevBackup` oluşturur (O-2) | `c3bacda1dac1968d4927f4666d50c8532a443814531e21cabf986e4e9118bed9` |
| `dev-mode-kindora-lenovo.ps1` | Servis `binPath`; v1 ise veritabanı geçişi (O-4) | `11dc208c93a7898ecc495744c238acae8337f1d4918e450af9f89362cbc958e8` |
| `restore-kindora-lenovo.ps1` | Canlı veritabanını yedekle değiştirir (G-C, ayrı onay) | `bb98eb2f61ea878ee80755ad2afe16da9af55d203fa5de899ad151d6aa37bff4` |

Lenovo'da çalıştırmadan önce karma denetimi:

```powershell
Get-FileHash .\inventory-kindora-lenovo.ps1 -Algorithm SHA256
```

### 3.6 Sentetik Windows CI doğrulaması (Lenovo kabulü değildir)

İş akışı `windows-lenovo-l0` (aşağıdaki çalıştırmalar `wp-lenovo-l0` dalında; 2026-12-24'ten beri `main`'de her push'ta), betik [ci/p1e6b1-lenovo-tools.ps1](../../ci/p1e6b1-lenovo-tools.ps1): GitHub `windows-2022`, gerçek `NT AUTHORITY\LocalService` servisi, **sentetik veri**, Windows PowerShell 5.1 (envanter, `-Verify` ve `-Status` ayrıca PowerShell 7.6.11 ile).

- [51365687029](https://github.com/mehmetakarim/Kindora/actions/runs/51365687029) (`3c4cb8e`): **FAIL** — 22 senaryodan 20 PASS, 2 FAIL. D-04 test beklentisi yanlıştı (yedeğin kendi yeniden başlatması sayılmamıştı). R-03 gerçek kusurdu: geri yüklemenin oluşturduğu `-wal` / `-shm` dosyalarını agent açamadı (`persistent=false`) — [NOTE-012](../solutions.md).
- [51366711100](https://github.com/mehmetakarim/Kindora/actions/runs/51366711100) (`5a15e8a`, düzeltmeyle): **PASS** — 22 PASS, 2 NOT RUN. Yeniden çalıştırmanın geçmesi ilk FAIL kaydını silmez.

| # | Senaryo | Sonuç (`5a15e8a`) |
|---|---|---|
| T-01 / T-02 | Dört betik yalnız ASCII; PowerShell 5.1 ve 7'de ayrıştırılıyor | PASS |
| I-01 | Envanter, Kindora kurulu değilken (5.1); hiçbir şey değişmedi | PASS |
| I-02 | Envanter, yükseltilmiş, kurulu, şema v1 — 5.1 ve 7: servis / hesap / `binPath` / SHA-256 / şema / sahip / IPC / monitör; ad ve SID maskeli; parmak izi (servis, PID, dosyalar, ACL, veri klasörü, görevler) değişmedi | PASS |
| I-03 | Envanterden sonra agent veritabanını yeniden kalıcı açıyor | PASS |
| I-04 | Envanter, **yükseltilmemiş** kabuktan | **NOT RUN** (çalıştırıcı hep yükseltilmiş) |
| I-05 | Envanter, `\Kindora\` görevi ve çalışan helper varken | **NOT RUN** (sentetik ortamda kurulu değil) |
| B-01 | Onay yazılmadan yedek: hiçbir şey değişmedi | PASS |
| B-02 | Yedek, servis çalışırken: v1, `integrity_check` tamam, önceki bütün kayıtlar var; klasör yalnız yönetici; servis yeniden kalıcı | PASS |
| B-03 | Yedek, servis durmuşken: içerik karması ve dosya karması canlıyla eşit | PASS |
| B-04 | Bir baytı değişmiş / dosyası eksik / manifestsiz yedek doğrulamadan geçmiyor | PASS |
| B-05 | `-wal` / `-shm` kalmış veritabanının yedeği (agent öldürüldü): WAL dahil, içerik canlıyla eşit, canlı dosyalar değişmedi | PASS |
| D-01 | `-Status` salt okunur (5.1 ve 7) | PASS |
| D-02 | `-Enable` reddediyor: yedek yok · bozuk yedek · v1 ve izin yok · 24 saatten eski yedek · DEV dosyası var · klasöre Users yazabiliyor · onay yok — her birinde `binPath` ve servis aynı | PASS |
| D-03 | Geçiş yapılamıyor (agent yedeği yazamıyor → `DB_BACKUP_FAILED`, `reason=backup_failed`): veritabanı v1 ve sağlam, yarım dosya yok, bayraklar geri alındı | PASS |
| D-04 | `-Enable` + doğrulanmış yedek: tek agent yedeği, tek v1 → v2 geçişi, önceki kayıtlar duruyor, geçiş bayrağı kaldırıldı, kısıtlama **uygulanmadı** | PASS |
| D-05 | v2'de `-Enable` yinelenebilir: geçiş yok, yeni `.bak` yok | PASS |
| D-06 | `-Disable` (G-A): bayraksız servis, v2'de kalıcı ölçüm, DEV dosyası silindi | PASS |
| R-01 | Geri yükleme bozuk yedeği ve onaysız çalıştırmayı reddediyor | PASS |
| R-02 | G-C: v2 verisi `replaced-…` altında sağlam saklandı; canlı içerik yedeğe eşit (v1); dosya sahibi korundu; agent kalıcı yazıyor | PASS |
| R-03 | `-wal` / `-shm` içeren yedeğin geri yüklenmesi; agent betiğin oluşturduğu dosyaları açıp WAL'ı kurtarıyor | PASS (ilk çalıştırmada FAIL) |
| R-04 | `-RestoreProgram`: program dosyaları yedeğe eşit, servis kalıcı | PASS |
| Z-01 | Son envanter; bu araçlarla hiç kısıtlama uygulanmadı | PASS |

Aynı iş akışında `cargo test -p restriction-store`: 25 test PASS (yedeğin WAL içeriğiyle tutarlı anlık görüntü olması, yedek hatasında yarım dosya kalmaması, geçiş ortasında hatada v1'in değişmemesi, v1 tablolarının satır / karma eşitliği).

**O-2 uyarlaması — servis kurulu değilken soğuk yedek (2026-12-23).** Gerçek Lenovo envanteri (operatör raporu): Windows 11 Pro 26H2; `KindoraAgentDev` **kurulu değil**; Kindora süreci yok; `C:\Program Files\KindoraDev` yok; LocalService veri klasöründe `kindora.db` var, başlığa göre şema v1, WAL kipi. Önceki betik servis yokken çıkış kodu 1 veriyordu; O-2 onayı verildiği hâlde yedek alınamadı. Yeni davranış:

- Servis yoksa hiçbir servis **oluşturulmaz veya başlatılmaz**. Herhangi bir `kindora*` süreci çalışıyorsa ya da başka adla bir Kindora servisi varsa **reddedilir**.
- Her kipte (servisli / servissiz) `kindora.db`, `-wal`, `-shm` önce **paylaşımsız** ve yalnız okuma için açılır. Başka bir sürecin açık tanıtıcısı varsa açılış başarısız olur → hiçbir şey kopyalanmaz, yarım klasör kaldırılır, çıkış kodu 1. Açılış başarılıysa kopya boyunca başka kimse dosyaları açamaz; üç dosya aynı anda tutulur ve birlikte kopyalanır.
- Canlı dosyalara yazılmaz: kopyadan önce ve sonra karma, boyut ve değişiklik zamanı karşılaştırılır.
- Servis kuruluyken davranış aynıdır (durdur → kopyala → çalışıyorduysa başlat); manifestte `service_installed` alanı eklendi.

[51374147689](https://github.com/mehmetakarim/Kindora/actions/runs/51374147689) (`d574ca0`): **PASS** — 27 PASS, 2 NOT RUN (önceki 22 senaryo yeni betikle yeniden PASS; servis çalışırken B-02, servis durmuşken B-03).

| # | Senaryo (servis kurulu değil) | Sonuç (`d574ca0`) |
|---|---|---|
| N-01 | Temiz veritabanı: onaysız çalıştırma hiçbir şey değiştirmedi; yedek alındı; servis / kurulum klasörü / agent **oluşmadı**; canlı dosyalar bayt, boyut ve zaman olarak aynı; içerik karması canlıyla eşit, `integrity_check` tamam; klasör yalnız SYSTEM + Administrators; `-Verify` (5.1 ve 7) salt okunur | PASS |
| N-02 | Başka bir tanıtıcı veritabanını açık tutarken: reddedildi (kod 1), yedek klasörü kalmadı, canlı veri aynı | PASS |
| N-03 | `kindora-agent.exe` adlı bir süreç çalışırken: reddedildi (kod 1), nedeni yazıldı | PASS |
| N-04 | Kalmış `-wal` / `-shm` ile: üç dosya birlikte ve bayt bayt aynı; WAL dahil içerik canlıyla eşit; canlı dosyalar değişmedi | PASS |
| N-05 | Envanter servis yokken veritabanı başlığını okuyor; canlı veri aynı | PASS |

Sınır: paylaşımsız açılış, dosyada **veri okuma/yazma/silme** tanıtıcısı olan her süreci yakalar; yalnız öznitelik okuyan tanıtıcıları (ör. dizin tarayan bir araç) yakalamaz — bunlar içeriği değiştiremez. Türkçe Windows 11 26H2'de ve gerçek veritabanı boyutunda **sınanmadı**.

**Bu doğrulamanın kapsamadıkları (hepsi NOT RUN):** gerçek Lenovo; yükseltilmemiş kabuk; `\Kindora\` görevi ve çalışan helper; yayımlanmış P1.D ikilisi kuruluyken yedek ve `-Enable` reddi; aylar süren gerçek veriyle büyük veritabanı; Türkçe Windows; yedek sırasında güç kesintisi; değiştiren betiklerin PowerShell 7 ile çalıştırılması (yalnız ayrıştırma ve salt okunur kipler sınandı).

### 3.7 Ön koşul denetim listesi

| # | Ön koşul | Durum |
|---|---|---|
| P-1 | `HEAD` = `origin/main` = `e4e15ed`; 15 / 15 CI PASS | **PASS** (2026-12-23) |
| P-2 | Envanter alındı ve incelendi | Kısmen: operatör özet bildirdi (servis ve kurulum yok, veritabanı v1 / WAL); tam çıktı (hesap türü, monitör, ACL) henüz incelenmedi |
| P-3 | Hesap türü, konsol oturumu, tek monitör teyit edildi | NOT RUN |
| P-4 | Yedek / DEV / geri dönüş betikleri sentetik Windows CI'da doğrulandı | **PASS** (`5a15e8a`, §3.6) |
| P-5 | Y-1 soğuk kopya alındı, karmalar eşit | NOT RUN — O-2 **onaylandı**; ilk deneme betik servis bulamadığı için reddetti (hiçbir şey değişmedi), uyarlanmış betikle yeniden denenecek |
| P-6 | Geri dönüş adımları bu belgede ve CI'da doğrulanmış | **PASS** (sentetik; Lenovo'da NOT RUN) |
| P-7 | Kurulum klasörü sahibi / ACL'i P1.E.4 modeliyle uyumlu | NOT RUN (envanter) |
| P-8 | Paket SHA-256'ları Lenovo'da eşleşti | NOT RUN |
| P-9 | Kaydedilmemiş kullanıcı işi yok; masaüstü uygulaması kapalı | Her oturumda operatör |

## 4. Onay noktaları

Her biri ayrı, açık kullanıcı onayı ister; biri diğerini kapsamaz.

| # | Adım | Neyi değiştirir |
|---|---|---|
| O-1 | Doğrulama betiklerini geçici dalda Windows CI'da çalıştırmak — **verildi (2026-12-23), yapıldı** | Uzak depoya geçici dal (`main` değil) |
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
