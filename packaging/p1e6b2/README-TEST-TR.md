# Kindora P1.E.6B.2 — Çoklu Monitör DEV Test Paketi (ÜRETİM İÇİN DEĞİLDİR)

Bu paket, DEV mola penceresinin **her monitörde ayrı pencere** olarak açılmasını dener. Mevcut kurulumu **günceller**; kullanım süresi veritabanına (SQLite şema v2) dokunmaz ve **yeni geçiş (migration) yapmaz**.

- **Varsayılan davranış değişmedi.** Kısıtlama özelliği ve çoklu monitör kipi kapalıdır; yalnız aşağıdaki DEV bayraklarıyla açılır.
- Pencereler `TOPMOST` değildir, odak almaz, başlık çubuğu ve kapatma düğmesi vardır. Klavye/fare engellenmez, Windows oturumu kilitlenmez. **Bu bir kullanım kısıtlaması değildir.**
- Bu paket Windows CI'da sınandı; ikinci monitör ve farklı ölçek orada **benzetimdi**. Gerçek iki monitör ilk kez bu testte ölçülür.
- Her adımı siz çalıştırırsınız. Betikler kendini yönetici yetkisine yükseltmez ve onay sözcüğü yazılmadan hiçbir şeyi değiştirmez.
- EXE dosyaları imzasızdır; SmartScreen uyarısı beklenir. Önce SHA-256 doğrulayın.

**Paket içeriği:**

| Dosya | Ne işe yarar | Değiştirir mi |
|---|---|---|
| `kindora-agent.exe`, `kindora-helper.exe`, `kindora-desktop.exe` | Uygulama dosyaları (E.6B.2) | — |
| `install-kindora-test.ps1` | Kurar / günceller (P1.D betiği, değişmedi) | Program dosyaları, servis ayarı. Veriye dokunmaz |
| `status-kindora-test.ps1`, `uninstall-kindora-test.ps1` | Durum / kaldırma (P1.D, değişmedi) | Durum: hayır |
| `inventory-kindora-lenovo.ps1` | Envanter | Hayır (salt okunur) |
| `backup-kindora-lenovo.ps1` | Soğuk yedek (`C:\KindoraDevBackup\<zaman>`) | Servisi kısa süre durdurur |
| `dev-mode-kindora-lenovo.ps1` | DEV özelliğini açar / kapatır | Servis `binPath` |
| `restore-kindora-lenovo.ps1` | Yedeğe tam geri dönüş | Canlı veritabanı (eskisi kenara kopyalanır) |
| `BUILD-INFO.txt`, `SHA256SUMS.txt` | Derleme bilgisi, sağlama değerleri | — |

> Yedek klasörü çocuğa ait kullanım verisi içerir; **cihazdan çıkarmayın**.

**PowerShell pencereleri:** *Yönetici PowerShell* = Başlat → "PowerShell" → sağ tık → *Yönetici olarak çalıştır*. *Normal PowerShell* = yönetici **değil**.

---

## 1. Doğrulama ve açma — Normal PowerShell

```powershell
cd $HOME\Downloads
(Get-FileHash .\Kindora-P1E6B2-Windows-x64.zip -Algorithm SHA256).Hash.ToLower()   # size bildirilen değerle aynı olmalı
Expand-Archive .\Kindora-P1E6B2-Windows-x64.zip -DestinationPath .\Kindora-P1E6B2 -Force
Get-ChildItem .\Kindora-P1E6B2 | Unblock-File
cd .\Kindora-P1E6B2
Get-ChildItem -File | Where-Object Name -ne 'SHA256SUMS.txt' | ForEach-Object { "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name }
Get-Content .\SHA256SUMS.txt   # iki liste aynı olmalı
```

Değerler eşleşmezse **durun**.

## 2. Güncelleme — Yönetici PowerShell (paket klasöründe)

Sıra önemlidir. Bir adım hata verirse devam etmeyin; §5'e bakın.

```powershell
# 2.1 Durum (salt okunur). Beklenen: schema v2. Çıktıyı saklayın.
powershell -NoProfile -ExecutionPolicy Bypass -File .\inventory-kindora-lenovo.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File .\dev-mode-kindora-lenovo.ps1 -Status

# 2.2 DEV özelliği açıksa kapatın ("KAPAT" yazılır). Veri değişmez.
powershell -NoProfile -ExecutionPolicy Bypass -File .\dev-mode-kindora-lenovo.ps1 -Disable

# 2.3 Soğuk yedek ("YEDEK" yazılır). Sonda yazan backup_dir=... yolunu not edin.
powershell -NoProfile -ExecutionPolicy Bypass -File .\backup-kindora-lenovo.ps1

# 2.4 Güncelleme. Servis başlatma türü ilk kurulumdakiyle AYNI kalsın: yedekteki
#     service-qc.txt içinde AUTO_START yazıyorsa -AgentStartMode Auto verin,
#     DEMAND_START yazıyorsa parametresiz çalıştırın. Oturum açılışı görevi
#     kuruluysa betik ona dokunmaz (-EnableHelperAutostart vermeyin).
powershell -NoProfile -ExecutionPolicy Bypass -File .\install-kindora-test.ps1 -AgentStartMode Auto

# 2.5 Denetim. Beklenen: schema v2, DEV bayrağı yok, kindora-agent.exe ve
#     kindora-helper.exe SHA-256 değerleri SHA256SUMS.txt ile aynı.
powershell -NoProfile -ExecutionPolicy Bypass -File .\inventory-kindora-lenovo.ps1
```

- `install-kindora-test.ps1` servisi durdurur, üç EXE'yi değiştirir, servisi **bayraksız** başlatır. Veritabanını açmaz, taşımaz, silmez.
- Yeni agent şema v2 dosyayı olduğu gibi kullanır. `--dev-restriction-migrate` bu güncellemede **hiç kullanılmaz**; `-AllowMigration` vermeyin.
- Bu noktada test etmeden bırakabilirsiniz: bayraksız kurulum yalnız süre ölçer.

## 3. Çoklu monitör testi

### 3.1 DEV özelliğini açma — Yönetici PowerShell

```powershell
# "DEV" yazılır. Yedek 24 saatten yeni olmalı. -AllowMigration YOK.
powershell -NoProfile -ExecutionPolicy Bypass -File .\dev-mode-kindora-lenovo.ps1 -Enable -BackupDir 'C:\KindoraDevBackup\<zaman>'
```

Betik şema v2 değilse veya yedek doğrulanmazsa reddeder ve hiçbir şeyi değiştirmez.

### 3.2 Kurtarma yolları (her testten önce hazır olsun)

En hafiften en ağıra:

1. Herhangi bir penceredeki **X** — bütün pencereler kapanır.
2. **Alt+Tab** / **Win+D**.
3. **Ctrl+Shift+Esc** → Görev Yöneticisi → `kindora-helper.exe` süreçlerini sonlandır.
4. Normal PowerShell: `taskkill /F /IM kindora-helper.exe`
5. Yönetici PowerShell: `sc.exe stop KindoraAgentDev` (pencereler ~5 sn içinde kalkar) veya `Remove-Item 'C:\Program Files\KindoraDev\kindora-dev-restriction.json'`
6. **Ctrl+Alt+Del** → Görev Yöneticisi / Oturumu kapat.

Testten önce kaydedilmemiş işinizi kapatın; bir Yönetici PowerShell ve Görev Yöneticisi açık dursun. Kısıtlama süresini kısa tutun (60–120 sn): süre dolunca pencereler kendiliğinden kalkar.

> Gözetmen ve ekran süreci **birlikte** donarsa pencereler kalır; otomatik kapanma garantisi yoktur. Kurtarma 3–6. yollardır.

### 3.3 Helper'ı çoklu monitör kipinde başlatma — Normal PowerShell

```powershell
Get-ScheduledTask -TaskPath '\Kindora\' -ErrorAction SilentlyContinue | Stop-ScheduledTask
taskkill /F /IM kindora-helper.exe
& 'C:\Program Files\KindoraDev\kindora-helper.exe' activity --launch manual --dev-restriction-surface --dev-surface-all-monitors
```

Bu pencere açık kaldıkça helper çalışır (Ctrl+C ile durur). Kipler:

| Bayraklar (`--dev-restriction-surface` ile birlikte) | Davranış |
|---|---|
| *(ek bayrak yok)* | Tek normal pencere (520 × 300) — eskisi gibi |
| `--dev-surface-full-size` | Yalnız ana monitörün çalışma alanında tek pencere — eskisi gibi |
| `--dev-surface-all-monitors` | **Yeni:** her monitörün çalışma alanında bir pencere |

### 3.4 Kısıtlama uygulama / kaldırma — Yönetici PowerShell

```powershell
function Set-KindoraDev([string]$json) {
    $f = 'C:\Program Files\KindoraDev\kindora-dev-restriction.json'
    [IO.File]::WriteAllText($f, $json, (New-Object Text.UTF8Encoding($false)))
    $acl = New-Object Security.AccessControl.FileSecurity
    $acl.SetSecurityDescriptorSddlForm('O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;AU)', 'Owner, Access')
    [IO.File]::SetAccessControl($f, $acl)
}
$id = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
# Uygula (90 sn; en çok 1800). Pencereler ~6 sn içinde açılır.
Set-KindoraDev ('{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"apply","request_id":' + $id + ',"duration_secs":90}')
# Kaldır. Pencereler ~6 sn içinde kalkar.
Set-KindoraDev ('{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"release","request_id":' + ($id + 1) + '}')
```

Her yeni istekte `request_id` öncekinden büyük olmalıdır (`$id` satırını yeniden çalıştırın).

### 3.5 Kontrol listesi

Ekranlar: 2560×1600 @%125 (ana) + 1920×1080 @%100. Her satır için PASS / FAIL / NOT RUN ve gördüğünüzü not edin.

| ID | Adım | Beklenen |
|---|---|---|
| M-01 | Uygula | Her monitörde bir pencere; iki görev çubuğu da görünür; pencere komşu monitöre taşmıyor |
| M-02 | Yazıları okuyun | İki ekranda da metin, geri sayım ve kapatma düğmesi okunaklı; %125 ekranda bulanık değil |
| M-03 | Başka programa tıklayın, Alt+Tab | Program öne gelir; pencereler odak çalmaz |
| M-04 | Ctrl+Shift+Esc, Ctrl+Alt+Del | Görev Yöneticisi ve güvenli masaüstü açılır |
| M-05 | Bir penceredeki X | **İki** pencere de kapanır; aynı istek için yeniden açılmaz |
| M-06 | Yeniden uygula, sonra kaldır | İki pencere de ~6 sn içinde kalkar |
| M-07 | Uygula (60 sn), bekleyin | Süre dolunca iki pencere de kalkar |
| M-08 | Uygula; ikinci monitörün kablosunu çıkarın, sonra takın | Çıkınca kalan ekranda tek pencere, ulaşılamayan pencere yok; takınca ikinci pencere geri gelir |
| M-09 | Uygula; Ayarlar → Ekran: ana ekranı değiştirin, sonra ölçeği (%100 ↔ %125) ve çözünürlüğü | Pencereler yeni çalışma alanlarına yerleşir; yazı ölçeğe uyar |
| M-10 | Uygula; görev çubuğunu otomatik gizleyin / geri alın | Pencere çalışma alanını izler |
| M-11 | Uygula; Yönetici PowerShell: `sc.exe stop KindoraAgentDev`, sonra `start` | Durunca iki pencere de ~5 sn içinde kalkar |
| M-12 | Uygula; Görev Yöneticisi'nden `kindora-helper.exe` sonlandırın | İki pencere de hemen kalkar |
| M-13 | Eski kipler: bayraksız ve `--dev-surface-full-size` | Eskisi gibi tek pencere (ölçümler yeni ikililerle tekrarlanır) |

Kayıtlar: `Get-Content "$env:LOCALAPPDATA\Kindora\helper\activity.log" -Tail 40`, ekran süreci için aynı klasördeki `activity.surface.log` (Normal) ve agent kaydı `C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp\kindora-agent-dev.log` (Yönetici). `surface_layout` ve `surface_shown` satırları monitör sayısını ve pencere konumlarını yazar.

## 4. Test bitince — Yönetici PowerShell

```powershell
# Helper penceresinde Ctrl+C, sonra ("KAPAT" yazılır):
powershell -NoProfile -ExecutionPolicy Bypass -File .\dev-mode-kindora-lenovo.ps1 -Disable
```

DEV dosyası silinir, servis bayraksız yeniden başlar, oturum açılışı görevi varsa helper'ı yeniden başlatır. Veri değişmez.

## 5. Geri dönüş

| Düzey | Ne zaman | Komut (Yönetici PowerShell) | Veri |
|---|---|---|---|
| **G-A** DEV kapat | Her test sonu, her FAIL | `dev-mode-kindora-lenovo.ps1 -Disable` | Dokunulmaz |
| **G-B** Önceki ikililere dön | Yeni ikililerde sorun varsa | Önceki paketin klasöründe `install-kindora-test.ps1` (aynı parametrelerle) | Dokunulmaz; şema v2 kalır, önceki E.6B.1 ikilileri v2'yi kullanır |
| **G-C** Tam geri dönüş | Yalnız siz isterseniz | `restore-kindora-lenovo.ps1 -BackupDir 'C:\KindoraDevBackup\<zaman>' -RestoreProgram` ("GERIYUKLE" yazılır) | Canlı veritabanı §2.3 yedeğiyle değişir; güncel hâli `C:\KindoraDevBackup\replaced-<zaman>\` altında **saklanır**. Yedekten sonraki süre canlı dosyada kalmaz. Program dosyaları da yedektekine döner |

- Önceki paket elinizde değilse G-C'nin `-RestoreProgram` seçeneği §2.3 yedeğindeki eski EXE'leri geri koyar.
- Hiçbir betik veriyi silmez. `uninstall-kindora-test.ps1 -DeleteData` **kullanmayın**.
- P1.D prerelease ikilisi (`p1d-windows-test.1`) şema v2 dosyada kalıcı çalışmaz; ona dönmeyin.

## 6. Bu paketin kanıtlamadıkları

Windows CI tek sanal ekranda çalışır. İkinci fiziksel monitör, tak-çıkar, gerçek %125 / %150 çizimi, ana ekran değişimi, otomatik gizlenen görev çubuğu, tam ekran uygulamalar, çok pencereli birlikte donma, oturum kapatma / kilit / uyku ve bu cihazın kendisi **sınanmadı**. Sonuçları yukarıdaki tabloyla bildirin.
