# Kindora — Doğrulanmış Teknik Sorunlar ve Çözümler

Yalnızca **gerçekte yaşanmış ve doğrulanmış** teknik sorunlar kaydedilir. Tasarım veya kabul bulguları buraya değil, [tasks.md](tasks.md) içindeki "Kayıtlı açık bulgular" tablosuna yazılır.

## Şablon

```markdown
### BUG-NNN — Kısa başlık
- **Belirti:**
- **Ortaya çıktığı koşul:** (OS/sürüm, cihaz, adımlar)
- **Kök neden:**
- **İşe yaramayan önemli denemeler:**
- **Uygulanan çözüm:**
- **Doğrulama yöntemi:**
- **İlgili görev, dosya veya commit:**
```

## Kayıtlar

### BUG-001 — Süreç düzeyi testler `kindora-helper` ikilisini bulamıyor (temiz derleme)

- **Belirti:** GitHub Actions `windows-2022` çalıştırması [40666717224](https://github.com/mehmetakarim/Kindora/actions/runs/40666717224): `windows_process_e2e` testi `helper_bin()` doğrulamasında panik (`windows_process_e2e.rs:32`), `cargo test` çıkış kodu 101.
- **Ortaya çıktığı koşul:** Temiz `target/` dizini (CI). `windows-agent` paketinin entegrasyon testleri, **başka bir paketin** (`windows-session`) ikilisini `target/<profil>/kindora-helper[.exe]` yolunda arıyor.
- **Kök neden:** Cargo, `cargo test` sırasında yalnız aynı paketin ikililerini entegrasyon testleri için derler (`CARGO_BIN_EXE_*`). Diğer paketin `[[bin]]` hedefi derlenmez; macOS'ta geçmesinin nedeni önceden çalıştırılmış `cargo build`'in bıraktığı ikiliydi (bayat ikili riski).
- **İşe yaramayan önemli denemeler:** Yok (ilk analizde tespit edildi).
- **Uygulanan çözüm:** CI'da `cargo test`'ten önce `cargo build --workspace --locked` adımı; test hata mesajı "önce `cargo build --workspace`" diye düzeltildi. Yerel komut sırası: `cargo build --workspace && cargo test --workspace`.
- **Doğrulama yöntemi:** macOS'ta `target/debug/kindora-helper` silinip `cargo test` → aynı panik yeniden üretildi; `cargo build` sonrası 38/38 test geçti. Windows doğrulaması: düzeltme commit'inin CI çalıştırması.
- **İlgili görev, dosya veya commit:** TASK-005; `.github/workflows/windows-p1a.yml`, `crates/windows-agent/tests/{dev_transport_e2e,windows_process_e2e}.rs`; hata commit'i `3c60d42`.
- **Not:** İleride `windows-agent` testlerinin helper'ı Cargo'nun artifact dependency özelliğiyle (kararlı hâle gelirse) derletmesi değerlendirilebilir.

### BUG-002 — CI hash dosyaları CRLF ile yazılıyor; Linux/macOS `sha256sum -c` başarısız

- **Belirti:** Başarılı CI çalıştırması [40667002377](https://github.com/mehmetakarim/Kindora/actions/runs/40667002377) artifact'ında `shasum -a 256 -c Kindora-P1A-Windows-x64.zip.sha256` → `No such file or directory`. `od -c` dosya adının `...zip\r\n` ile bittiğini gösterdi. Aynı sorun `SHA256SUMS.txt` için de geçerliydi.
- **Ortaya çıktığı koşul:** Hash dosyaları Windows runner'da PowerShell `Set-Content` ile üretilip Linux/macOS'ta doğrulandığında (ör. prerelease işinin `sha256sum -c` adımı).
- **Kök neden:** Windows'ta `Set-Content` satır sonu olarak CRLF yazar; GNU/BSD `sha256sum -c` `\r`'yi dosya adının parçası sayar.
- **İşe yaramayan önemli denemeler:** Yok.
- **Uygulanan çözüm:** Paketleme adımında metin dosyaları `[IO.File]::WriteAllText` ile LF satır sonuyla yazılır; doğrulama adımı CR içeren hash dosyasında CI'ı başarısız kılar.
- **Doğrulama yöntemi:** Hatalı artifact macOS'ta `tr -d '\r'` ile doğrulandığında tüm hash'ler eşleşti (içerik sağlam, yalnız biçim hatalı). Düzeltme sonrası CI artifact'ı macOS'ta doğrudan `shasum -a 256 -c` ile doğrulanacak.
- **İlgili görev, dosya veya commit:** TASK-005; `.github/workflows/windows-p1a.yml`; hata commit'i `36e657c`.

### BUG-003 — LocalService agent helper sürecini açamıyor (`OpenProcess=5`)

- **Belirti:** Kullanıcının gerçek Windows cihazında (mevcut Lenovo hesabı, `p1a-windows-test.1`) servis olarak çalışan agent'ın kaydı: `os_errors=OpenProcess=5` ve `outcome=Unauthorized(ExePathUnknown)`. Helper `hata: unauthorized`, `exit=3`. Agent, pipe üzerinden PID ve oturum kimliğini okuyabiliyordu.
- **Ortaya çıktığı koşul:** Agent `NT AUTHORITY\LocalService` hesabıyla servis olarak çalışıyor, helper etkileşimli oturumda kullanıcı hesabıyla çalışıyor (W-10). Konsol modunda agent ve helper aynı kullanıcı olduğu için görünmüyordu; P1.A.1 CI'ı servis kurmadığı için yakalayamadı.
- **Kök neden:** PID ve oturum pipe tanıtıcısından gelir (`GetNamedPipeClientProcessId` / `GetNamedPipeClientSessionId`) ve süreç erişimi gerektirmez. Exe yolu ise `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` ister ve bu çağrı helper sürecinin DACL'iyle denetlenir. Kullanıcı süreçlerinin varsayılan DACL'i (token default DACL) yalnız kullanıcıya/yöneticilere ve SYSTEM'e izin verir. CI'da ölçülen helper DACL'i: `D:(A;;0x1fffff;;;LA)(A;;0x1fffff;;;BA)(A;;0x1fffff;;;SY)`. LocalService (`S-1-5-19`) listede yok, yani `ERROR_ACCESS_DENIED` (5). LocalService'te `SeDebugPrivilege` de yoktur (olmamalıdır). Exe yolu bilinmeyince politika fail-closed reddetti.
- **Değerlendirilen ve seçilmeyen yöntemler:**
  - LocalSystem: kullanıcı talimatıyla dışlandı, en az yetki ilkesine aykırı.
  - `ImpersonateNamedPipeClient` ile kullanıcı adına açma: istemci `SECURITY_IDENTIFICATION` ile bağlanır, bu düzeyde nesne erişimi yapılamaz. Düzeyi yükseltmek sahte sunucunun kullanıcıyı taklit etmesine kapı açar.
  - `NtQuerySystemInformation(SystemProcessIdInformation)`: süreç açmadan yol verir ama belgelenmemiş bir sınıftır.
  - Toolhelp anlık görüntüsü: yalnız exe adı verir; yalnız ada güvenmek yasak.
  - Kimlik denetimini kaldırmak: yasak.
- **Uygulanan çözüm:**
  - Helper başlangıçta kendi süreç DACL'ine **yalnız** LocalService için `PROCESS_QUERY_LIMITED_INFORMATION` (0x1000) ACE'si ekler (`GetSecurityInfo` → `SetEntriesInAclW` → `SetSecurityInfo`; `ipc_protocol::transport::windows_pipe::grant_agent_process_query`).
  - Bu izin bellek erişimi, sonlandırma veya token erişimi vermez.
  - Kimlik doğrulama değişmedi: exe yolu yine işletim sisteminden okunur; oturum ≠ 0, ad ve dizin politikası uygulanır.
  - İzni vermeyen istemci yine `OpenProcess=5` ile reddedilir.
  - İzin başarısız olursa helper `process_query_grant_failed` kaydı yazar ve agent reddeder (fail closed).
- **Doğrulama yöntemi:**
  - Birim testi `helper_grants_only_query_limited_to_local_service`: DACL'e tam olarak `(A;;0x1000;;;LS)` eklendiğini, işlemin idempotent olduğunu doğrular.
  - CI adımı [`ci/p1a-localservice-e2e.ps1`](../ci/p1a-localservice-e2e.ps1), [çalıştırma 40720517755](https://github.com/mehmetakarim/Kindora/actions/runs/40720517755). Release EXE'ler test rehberindeki komutlarla (Windows PowerShell 5.1) gerçek LocalService servisi olarak kuruldu. Sonuçlar:
    - ACE'siz yabancı istemci (powershell.exe): `os_errors=OpenProcess=5 outcome=Unauthorized(ExePathUnknown)`, cihazdaki hatanın birebir yeniden üretimi.
    - Helper PING/STATUS/HEALTH: `exit=0`, `exe="C:\\Program Files\\KindoraDev\\kindora-helper.exe" os_errors=- outcome=PeerClosed`.
    - Farklı dizindeki kopya: `Unauthorized(ExeDirMismatch)`.
    - Servis durdu ve silindi.
  - Gerçek cihaz doğrulaması: `p1a-windows-test.2` ile kullanıcı testi bekleniyor.
- **İlgili görev, dosya veya commit:** TASK-006 (P1.A.2); `crates/ipc-protocol/src/transport/windows_pipe.rs`, `crates/windows-session/src/main.rs`, `crates/windows-agent/tests/windows_pipe_smoke.rs`, `ci/p1a-localservice-e2e.ps1`, `.github/workflows/windows-p1a.yml`; düzeltme commit'i `a031ab7`.
- **Kalan risk:** Aynı makinedeki diğer LocalService servisleri de helper'ın exe yolunu ve zamanlarını sorgulayabilir. İleride servis SID'i (`NT SERVICE\KindoraAgent`, `sc.exe sidtype ... restricted`) ile daraltılabilir (ADR-0006).
- **Ek bulgu (aynı faz):**
  - Önceki rehberdeki `sc.exe create ... binPath= "\"C:\Program Files\...\" service"` satırı PowerShell'de güvenilir değildir; iç tırnaklar PowerShell 5.1'de bozulur.
  - Rehber ve CI artık `sc.exe --% create ...` kullanıyor; CI'da PowerShell 5.1 ile `sc.exe qc` çıktısı doğrulandı.

### BUG-004 — Windows CI'da Prettier tüm ön yüz dosyalarını reddediyor (CRLF checkout)

- **Belirti:** [40753324808](https://github.com/mehmetakarim/Kindora/actions/runs/40753324808) çalıştırmasında `npm run format:check` başarısız oldu: "Code style issues found in 30 files". macOS'ta aynı komut geçiyordu.
- **Ortaya çıktığı koşul:** GitHub-hosted `windows-2022` runner'ında `actions/checkout`. Depoda `.gitattributes` yoktu.
- **Kök neden:** Windows'ta Git'in `core.autocrlf=true` varsayılanı metin dosyalarını CRLF ile çıkarır. Prettier'ın `endOfLine: "lf"` varsayılanı her satırı fark olarak görür. Aynı risk BUG-002'deki hash dosyası sorununa da yol açar.
- **Uygulanan çözüm:** Kök `.gitattributes` dosyası: `* text=auto eol=lf`; görsel ve font dosyaları `binary`. Depoda mevcut CRLF dosyası olmadığı `git add --renormalize .` ile doğrulandı.
- **Doğrulama yöntemi:** Düzeltme commit'inin (`2fb82cf`) `windows-p1b` çalıştırmasında format denetimi.
- **İlgili görev, dosya veya commit:** TASK-007; `.gitattributes`; hata commit'i `1695264`.

### BUG-005 — .NET `StandardInput` BOM'u köprü isteğini reddettiriyor

- **Belirti:** `windows-p1a` çalıştırması [40753324764](https://github.com/mehmetakarim/Kindora/actions/runs/40753324764), LocalService betiği adım 3b:
  - Köprü bağlandı ve SERVICE snapshot'ı geldi.
  - PowerShell'den yazılan `{"op":"refresh"}` sonrasında 3 sn içinde yeni snapshot gelmedi: `TIMEOUT: bridge line /"type":"snapshot"/`.
- **Ortaya çıktığı koşul:** Helper `System.Diagnostics.Process` ile `RedirectStandardInput` kullanılarak başlatılıyor (Windows PowerShell 5.1 / .NET Framework). Rust testleri (Rust'tan yazılan stdin) geçiyordu.
- **Kök neden:**
  - .NET'in `StandardInput` yazıcısı, giriş kodlaması UTF-8 olduğunda akışın başına BOM (`EF BB BF`) yazabilir.
  - Katı ayrıştırıcı ilk satırı `\u{feff}{"op":"refresh"}` olarak görüp reddetti.
  - Ayrıca ret olayı yalnız bir sonraki olayla birlikte yazıldığı için hata 3 sn'lik yoklamaya kadar görünmedi.
  - (Çıkarım: BOM, macOS'ta önekli satırla yeniden üretildi; Windows doğrulaması düzeltme sonrası CI'dadır.)
- **Uygulanan çözüm:**
  - `ipc_protocol::bridge` yalnız baştaki BOM'u atar; diğer her şey yine reddedilir.
  - Helper reddedilen satırı **hemen** `request_rejected` olarak bildirir.
  - Birim testine BOM'lu satır eklendi.
- **Doğrulama yöntemi:**
  - macOS: `printf '\xef\xbb\xbf{"op":"refresh"}\n{"op":"LOCK"}\n' | kindora-helper bridge` komutunda refresh kabul edildi, LOCK anında reddedildi.
  - Windows: düzeltme commit'inin LocalService betiği.
- **İlgili görev, dosya veya commit:** TASK-007; `crates/ipc-protocol/src/bridge.rs`, `crates/windows-session/src/main.rs`; hata commit'i `1695264`, düzeltme `2fb82cf`.

### NOTE-006 — macOS'ta Windows hedefli clippy, gömülü SQLite nedeniyle derlenemiyor

- **Belirti:** P1.C'de `cargo clippy --workspace --target x86_64-pc-windows-msvc` macOS'ta `libsqlite3-sys` derleme betiğinde durdu: `fatal error: 'stdlib.h' file not found`.
- **Ortaya çıktığı koşul:** `rusqlite` `bundled` özelliğiyle SQLite C kaynağını derler. macOS'ta MSVC/Windows SDK başlıkları yoktur. `LIBSQLITE3_SYS_BUNDLING=0` ve macOS SDK başlıklarıyla denemeler de başarısız oldu.
- **Kök neden:** Çapraz derleme için Windows C araç zinciri gerekir; Rust kodu değil, C bağımlılığı derlenemiyor.
- **Uygulanan çözüm:**
  - macOS'ta SQLite'a bağlı olmayan crate'ler Windows hedefiyle denetlenir: `cargo clippy -p ipc-protocol -p agent-core -p windows-session --all-targets --target x86_64-pc-windows-msvc -- -D warnings`.
  - `windows-agent` ve `screen-time`'ın Windows kodu (`platform.rs`) yalnız Windows CI'da (`windows-2022`, MSVC) derlenir ve test edilir.
- **Doğrulama yöntemi:** P1.C commit'inin `windows-p1c` çalıştırmasında `cargo build/test/clippy --workspace`.
- **İlgili görev, dosya veya commit:** TASK-008; `Cargo.toml` (`rusqlite` bundled), `crates/windows-agent/src/platform.rs`.

### NOTE-007 — `windows-sys` `WNDCLASSW` / `RegisterClassW` için `Win32_Graphics_Gdi` özelliği gerekir

- **Belirti:** P1.D'de oturum sonu penceresi (`crates/windows-session/src/session_end.rs`) Windows hedefli clippy'de `no RegisterClassW / WNDCLASSW in Win32::UI::WindowsAndMessaging` hatası verdi.
- **Kök neden:** `windows-sys` 0.61'de bu öğeler `#[cfg(feature = "Win32_Graphics_Gdi")]` arkasındadır (`HBRUSH` alanı). Yalnız `Win32_UI_WindowsAndMessaging` yetmez.
- **Uygulanan çözüm:** Kök `Cargo.toml` `windows-sys` özelliklerine `Win32_Graphics_Gdi`, `Win32_UI_WindowsAndMessaging` ve `Win32_System_LibraryLoader` eklendi.
- **Doğrulama yöntemi:** macOS'ta `cargo clippy -p windows-session --target x86_64-pc-windows-msvc --all-targets -- -D warnings` PASS; Windows CI'da `session_end` testi gerçek `WM_ENDSESSION` iletisiyle.
- **İlgili görev, dosya veya commit:** TASK-009; `Cargo.toml`, `crates/windows-session/src/session_end.rs`.

### NOTE-008 — Lenovo'da uyku süresi "uyku" değil "ölçülemeyen" sayıldı (P1.C C-08)

- **Belirti:** `p1c-windows-test.1` Lenovo testinde Windows uykusundan sonra uyku sayacı 0 kaldı, ölçülemeyen süre arttı; aktif süre artmadı.
- **Ortaya çıktığı koşul:** Gerçek Lenovo dizüstü, Başlat → Güç → Uyku. Model, Windows sürümü ve Modern Standby (S0ix) olup olmadığı raporlanmadı.
- **Kök neden:** **Doğrulanmadı.** Olası nedenler [Çıkarım]:
  - Servise `PBT_APMSUSPEND` / `PBT_APMRESUMEAUTOMATIC` gelmedi (Modern Standby'da beklenen davranış olabilir).
  - Agent döngüsü uyku boyunca kesilmeden işledi; helper raporu eskidi (`STALE_REPORT`).
  - Monoton saat uykuda ilerlemedi; aralık 5 sn'yi aşınca `UNKNOWN` yazıldı.
- **Uygulanan çözüm:** Davranış güvenli yönde (aktif sayılmıyor) ve README C-08 bunu kabul ediyor. P1.D'de doğrulanamayan uyku zorla `SUSPENDED` yapılmadı. Agent artık pil durumu değişimi dışındaki bütün `POWER_EVENT` türlerini `event=power_event event=… applied=…` olarak kaydeder.
- **Doğrulama yöntemi:** P1.D Lenovo D-11 (isteğe bağlı): uyku sonrası agent kaydındaki `power_event` satırları ve tanılamadaki ölçülemeyen nedeni.
- **İlgili görev, dosya veya commit:** TASK-008, TASK-009; `crates/windows-agent/src/service.rs`.

### NOTE-009 — `Export-ScheduledTask` varsayılan değerleri yazmaz; görev denetimi nesne özellikleriyle yapılır

- **Belirti:** P1.D ilk CI çalıştırmasında ([41043545839](https://github.com/mehmetakarim/Kindora/actions/runs/41043545839)) kurulum, görev ve helper başlatma başarılı oldu. Buna rağmen `task: LeastPrivilege + InteractiveToken` denetimi başarısız oldu.
- **Kök neden:** Dışa aktarılan XML, varsayılan olan `<RunLevel>LeastPrivilege</RunLevel>` gibi öğeleri içermiyor. Boş alan, beklenen değerle karşılaştırılınca hata verdi.
- **Uygulanan çözüm:** `ci/p1d-background-e2e.ps1` görevi `Get-ScheduledTask` nesnesinden denetler: `Principal.RunLevel=Limited`, `LogonType=Interactive`, `Settings.*`, tetikleyici sınıfları ve `Actions`.
- **Aynı incelemede düzeltilen tasarım açığı [Çıkarım]:**
  - Oturum açılışı tetikleyicisinin tekrarı (`Repetition`) yalnız tetikleyici gerçekten ateşlenince başlar. Kurulumdan veya elle başlatmadan sonra çöken helper, bir sonraki oturum açılışına kadar yeniden başlatılmazdı.
  - Yeniden denetim ayrı bir zaman tetikleyicisine taşındı. Kurulum ve kaldırma, süreçleri sonlandırmadan önce görevi durdurur (`Stop-ScheduledTask`); böylece `IgnoreNew` yeni örneği engellemez.
- **Doğrulama yöntemi:** `windows-p1d` CI §4 (helper sonlandırılır → zaman tetikleyicisi yeniden başlatır).
- **İlgili görev, dosya veya commit:** TASK-009; `packaging/p1d/install-kindora-test.ps1`, `ci/p1d-background-e2e.ps1`.

### BUG-006 — `runtime_persists_and_reports_only_from_console_session` Windows CI'da zamanlamaya bağlı başarısız

- **Belirti:** P1.D ikinci CI çalıştırmasında ([41045437248](https://github.com/mehmetakarim/Kindora/actions/runs/41045437248)) P1.C birim testi `status` beklentisinde paniğe düştü. Aynı kod önceki çalıştırmada geçmişti.
- **Kök neden:** Test, çalışma zamanı başladıktan sonra sabit 400 ms bekleyip durumu okuyordu. Yavaş Windows runner'da yeni kiralama testiyle paralel SQLite açılışı bu süreyi aştı.
- **Uygulanan çözüm:** Sabit uyku kaldırıldı. Test, durum ve sağlık denetimi hazır olana kadar en çok 10 sn bekler.
- **Doğrulama yöntemi:** macOS'ta 3 ardışık çalıştırma; sonraki `windows-p1d` CI.
- **İlgili görev, dosya veya commit:** TASK-009; `crates/windows-agent/src/screen_time.rs`.

### NOTE-010 — Lenovo D-05: helper sonlandırıldıktan sonra yeniden başlamadı gözlemi (P1.D.1 araştırması)

- **Belirti (Lenovo, `p1d-windows-test.1`):**
  - Helper çalışırken görev `Running` durumundaydı ve son sonuç `0x800710E0` idi.
  - `Stop-Process -Id <helper>` sonrasında görev `Ready` oldu; `LastRunTime 19:09:06`, `NextRunTime 19:14:04`, `LastTaskResult 0`.
  - Raporlayıcı `DESKTOP_BRIDGE` oldu.
  - Sonraki kontrolde helper yoktu ve `LastRunTime` değişmemişti. Kontrolün 19:14:04'ten sonra yapıldığı doğrulanmadı.
- **`0x800710E0` (doğrulandı):**
  - `HRESULT_FROM_WIN32(4320)` = `ERROR_REQUEST_REFUSED` ("The operator or administrator has refused the request").
  - CI'da zaman tetikleyicisi, helper çalışırken ateşlendiğinde Görev Zamanlayıcısı olay **322**'yi yazdı ("did not launch task … because instance … of the same task is already running"). Aynı anda `LastRunTime` güncellendi ve `LastTaskResult = 0x800710E0` oldu.
  - Bu, `IgnoreNew` politikasının beklenen ve zararsız sonucudur; hata değildir.
  - Lenovo'daki `19:09:06` / `19:14:04` değerleri, kurulumdaki 5 dk'lık zaman tetikleyicisinin aynı takvimine (`:04`) uyar. Yani tetikleyici Lenovo'da da ateşleniyor ve reddediliyordu.
- **Kurtarma (CI'da yeniden üretildi):**
  - Ortam: varsayılan 5 dk, gerçek `windows-2022`, [çalıştırma 41093442720](https://github.com/mehmetakarim/Kindora/actions/runs/41093442720).
  - Kill sonrası görev `Ready` oldu, `LastTaskResult 0x0` (olay 201/102 "successfully completed").
  - `NextRunTime` 17:11:11'de olay **107** ("due to a time trigger condition") ve **129** (PID 3668) geldi. Yeni helper'ın üst süreci 3668'dir.
  - Kill'den sonra elle başlatma (olay 110) yok.
  - Raporlayıcı köprüden `BACKGROUND_LOGON_TASK`'a geri döndü (`REPORTER_TAKEOVER`). Helper `previous_exit=unclean` kaydetti. Kill → yeniden başlama 265 sn.
- **Kök neden:**
  - Yazılım veya görev yapılandırması hatası **bulunamadı**. Mekanizma tasarlandığı gibi bir sonraki zaman tetikleyicisinde (en çok 5 dk) kurtarıyor.
  - Lenovo gözleminin en olası açıklaması kontrolün `NextRunTime`'dan önce yapılmasıdır [Çıkarım; kanıtlanmadı].
  - Lenovo'da Görev Zamanlayıcısı Operational günlüğü varsayılan olarak kapalıdır; olay kanıtı yoktur.
- **Bulunan yan hata (belge):** Belgeler `RestartOnFailure`'ın (1 dk × 3) ek güvence olduğunu söylüyordu. Sonlandırılan helper'da `conhost` 0 koduyla çıktığı için bu ayar hiç devreye girmez. ADR-0015 ve P1.D raporu düzeltildi. Ayar zararsız olduğu için paket değişmedi.
- **`NextRunTime` kayması (CI'da gözlendi):** `Get-ScheduledTaskInfo` runner'da `LastRunTime`/`NextRunTime` değerlerini gerçek tetiklenmeden ~30 sn sonra gösterdi. Örnek: olay 107 17:36:03, `NextRunTime` 17:36:36; görevin `StartBoundary` saniyesi `:02`. Kanıt için olay kaydı esas alınır. Lenovo tekrar rehberi `NextRunTime`'dan sonra 1 dk ek bekleme ister.
- **CI test düzeltmesi:** Kill öncesi henüz sınıflanmamış (bekleyen) süre sonradan sınıflandığı için "sonra − önce ≤ kesinti" denetimi geçersizdi. Doğru sınır, günlük toplamın kurulumdan beri geçen gerçek süreyi aşmamasıdır.
- **Doğrulama yöntemi:** `ci/p1d-recovery-e2e.ps1` (`windows-p1d` iş akışı); Lenovo'da D-05 tekrarı ([rehber](background/p1d-d05-retest-tr.md)).
- **İlgili görev, dosya veya commit:** TASK-009; `ci/p1d-recovery-e2e.ps1`, ADR-0015.

### OBS-011 → BUG-011 — Oturum kapanışında `session_ending` sonrası `previous_exit state=unclean` (P1.E.1'de doğrulandı ve düzeltildi)

- **Gözlem (Lenovo, P1.D D-08 ve D-09):** Oturum kapatma ve Windows yeniden başlatma sırasında helper günlüğüne `event=session_ending` yazıldı. Bir sonraki açılışta yeni helper `event=previous_exit state=unclean` kaydetti. Kabulü engellemedi: helper yeniden başladı, süreler korundu.
- **Beklenen:** `WM_ENDSESSION` sonrası ana döngü biter, iz dosyası (`activity.log.running`) silinir. Böylece bir sonraki açılış `unclean` yazmaz.
- **Durum:** Neden **doğrulanmadı**. Günlükte `helper_stopped` satırının bulunup bulunmadığı raporlanmadı.
- **Hipotezler [Çıkarım; cihazda doğrulanmadı]:**
  - **H1 (koddan destekli):**
    - Helper `ctrlc` 3.5.2 kullanıyor. Bu kütüphanenin Windows işleyicisi (`os_handler`) **her** konsol olayında, `CTRL_CLOSE_EVENT` / `CTRL_LOGOFF_EVENT` / `CTRL_SHUTDOWN_EVENT` dahil, kapanma bayrağını ayarlayıp hemen `TRUE` döner.
    - Windows bu üç olayda işleyici döndükten sonra süreci **beklemeden sonlandırır**.
    - Görev helper'ı `conhost --headless` altında başlattığı için oturum sonunda `conhost` `CTRL_CLOSE_EVENT` göndermiş olabilir. Bu durumda süreç, `WM_ENDSESSION` işleyicisinin 2 sn bekleme penceresinden önce sonlanır ve iz silinmez.
  - **H2:** `WM_ENDSESSION` geldiğinde ana döngü, agent'a giden ve en çok 3 sn süren bir isteğin içindeyse 2 sn'lik pencere yetmeyebilir.
  - **H3:** Windows oturum sonunda süreci zaman aşımıyla sonlandırdı.
- **Etkisi:** Yalnız tanılama doğruluğu: temiz kapanış "unclean" görünür. Ölçüm, süre ve kurtarma etkilenmedi. Süre agent'ta sayılır; helper'ın kalıcı durumu yoktur.
- **Doğrulama önerisi (onay gerekir, kod değişikliği):**
  1. Lenovo günlüğünde `session_ending` ile bir sonraki `helper_started` arasında `helper_stopped` var mı, bakılır.
  2. H1 için en küçük düzeltme: `CTRL_CLOSE`/`LOGOFF`/`SHUTDOWN` olaylarında işleyici, ana döngünün iz dosyasını silmesini kısa süre (≤2 sn) bekledikten sonra dönmeli.
  3. Windows CI'da `GenerateConsoleCtrlEvent` ile `CTRL_CLOSE` benzetimi ve iz dosyası denetimi yapılır.
- **Planlama:** P1.E'nin ilk alt görevi **E.1** olarak planlandı (K-9; [TASK-010](tasks.md), [plan §8](plans/p1e-proposal.md)).
- **İlgili görev, dosya veya commit:** TASK-009, TASK-010; `crates/windows-session/src/{main,session_end}.rs`, `RunMarker`.

#### P1.E.1 sonucu (2026-10-31)

- **Yeniden üretim (gerçek Windows olayı):**
  - Ortam: `windows-2022` CI.
  - Helper `conhost` konsolu altında çalıştırıldı. Konsol penceresine `WM_CLOSE` gönderildi; `conhost` bunu `CTRL_CLOSE_EVENT` olarak iletti.
  - Düzeltmeden önce **3/3 UNCLEAN**: helper 2–8 ms'de sonlandı; `shutdown_requested` dahi yazılmadı; `helper_stopped` yok, iz dosyası kaldı. Çalıştırma `p1e1-obs011` dalında, `windows-p1e1` iş akışı.
- **Kök neden (H1 doğrulandı):** `ctrlc` 3.5.2 Windows işleyicisi her konsol olayında hemen `TRUE` döner; Windows `CTRL_CLOSE`/`LOGOFF`/`SHUTDOWN` olaylarında işleyici döner dönmez süreci sonlandırır. H2 ve H3 gerekmedi.
- **Düzeltme (yalnız `windows-session`):**
  - Windows'ta `ctrlc` yerine `console_ctrl.rs` (`SetConsoleCtrlHandler`) kullanılıyor.
  - Close, Logoff ve Shutdown olaylarında işleyici kapanma bayrağını ayarlar. Ana döngünün izi silmesini **en çok 2 sn** bekleyip döner; kapanışı engellemez.
  - Ctrl+C ve Ctrl+Break hemen döner (davranış değişmedi). Unix'te `ctrlc` sürer.
  - Agent, IPC, SQLite ve kurulum betikleri değişmedi.
- **Doğrulama:**
  - Düzeltmeden sonra aynı test `-ExpectClean` ile **3/3 CLEAN**: işleyici 8–26 ms'de döndü; `shutdown_requested source=console_close`, `helper_stopped`, iz silindi.
  - Windows birim testi: Ctrl+C anında döner; kapanış ana döngüyü bekler; döngü bitmezse en çok 2 sn.
  - P1.A–P1.D regresyonu: [TASK-010](tasks.md) kaydında.
- **Doğrulanmayan (NOT RUN):** gerçek oturum kapatma ve Windows yeniden başlatma (CI'da yapılamaz). Lenovo'da isteğe bağlı doğrulanır: oturumu kapat/aç → `previous_exit` satırı yok.

### BUG-012 — Köprü, agent başlarken bağlanırsa kullanım süresini kalıcı olarak "desteklenmiyor" sayıyor (düzeltildi, 2026-12-08)

- **Belirti:** P1.E.2 commit'inin (`686802a`) `windows-p1d` çalıştırması ([47906190475](https://github.com/mehmetakarim/Kindora/actions/runs/47906190475)) Rust test adımında 75 dakikalık zaman aşımına kadar bekledi ve iptal edildi. Aynı commit'te p1a, p1b, p1c ve p1e1 aynı testleri geçti.
- **Kayıttaki kanıt:**
  - P1.C testi `screen_time_policy_persistence_and_restart` 20:02:07'de "başlangıç: beklenen kullanım süresi durumu gelmedi" ile başarısız oldu.
  - Son köprü anlık görüntüsünde sağlık denetimi `screen_time_engine ok` ve `local_storage ok (sqlite schema v1)` gösteriyor, ama `screen_time: None`; agent çalışma süresi 18 sn.
  - Adım, test başarısız olduktan sonra 21:15'e kadar çıktı üretmeden bekledi.
- **Kök neden (asıl hata; koddan doğrulandı):**
  - `crates/windows-session/src/lib.rs` `Client::screen_time_cycle`: `GET_SCREEN_TIME` yanıtı `ScreenTime` değilse `screen_time_supported = false` yapılır ve o bağlantıda bir daha sorulmaz.
  - Agent, motorun ilk döngüsü durumu yayımlamadan önce bu isteğe `UNAVAILABLE` yanıtı verir.
  - Köprü bu kısa pencerede bağlanırsa (yavaş runner, SQLite açılışı) kullanım süresi o bağlantı boyunca hiç gösterilmez.
  - Bu, P1.C'den beri var olan bir yarış durumudur; E.2/E.3 değişiklikleriyle ilgisi yoktur (ilgili dosyalar değişmedi).
- **Takılmanın nedeni [Çıkarım; doğrulanmadı]:**
  - Test başarısız olunca başlattığı `kindora-agent` ve `kindora-helper bridge` süreçlerini kapatmıyor: `tests/screen_time_e2e.rs` içindeki `Agent` ve `Bridge` için `Drop` yok.
  - Yetim süreçler CI adımındaki `cargo test … | tee` borusunu açık tuttuğu için adım bitmedi.
- **Olası ürün etkisi:** Gerçek cihazda agent başlarken masaüstü açıksa kullanım süresi, köprü yeniden bağlanana (ör. masaüstü yeniden açılana) kadar görünmeyebilir. Ölçüm ve kayıt etkilenmez; yalnız gösterim.
- **Uygulanan çözüm:** Yok. Kullanıcı talimatı: başarısızlıkta kök neden raporlanır, ilgisiz kod kendiliğinden değiştirilmez.
- **Önerilen düzeltme (onay gerekir):**
  1. `UNAVAILABLE` yanıtında bayrağı kalıcı kapatmamak. Yalnız `UNKNOWN_COMMAND` (eski agent) kalıcı sayılır; `UNAVAILABLE` sonraki döngüde yeniden denenir.
  2. Test yardımcılarına süreçleri sonlandıran `Drop` eklemek; böylece başarısız test CI adımını askıda bırakmaz.
- **Doğrulama yöntemi:** Düzeltme yapılırsa agent başlangıcını geciktiren bir test + Windows CI'da tekrarlı çalıştırma.
- **İlgili görev, dosya veya commit:** TASK-008 (kaynağı), TASK-010 (bulunduğu yer); `crates/windows-session/src/lib.rs`, `crates/windows-agent/tests/screen_time_e2e.rs`.

#### BUG-012 düzeltmesi (2026-12-08, kullanıcı onayıyla)

- **Yeniden üretim (deterministik):**
  - Agent'a yalnız konsol modunda çalışan `--dev-engine-start-gate FILE` eklendi: motor, dosya oluşana kadar (en çok 60 sn) durum yayımlamaz. Bu sürede `GET_SCREEN_TIME` `UNAVAILABLE` döner. Servis modunda bu seçenek yoktur.
  - Yeni test `bridge_shows_screen_time_after_a_delayed_engine_start`, düzeltilmemiş helper ile macOS'ta 3/3 başarısız oldu; hata metni CI'dakiyle aynı ("beklenen kullanım süresi durumu gelmedi", `screen_time: None`).
  - Windows'ta yeniden üretim: `ci/bug012-bridge-race.ps1`, yayımlanmış `p1d-windows-test.1` helper'ını aynı kapılı agent'a karşı çalıştırır.
  - İlk taslak sabit 3 sn gecikme kullanıyordu ve yük altında kendisi zamana bağlı çıktı (köprü geç başlayınca pencere kaçtı). Kapı dosyasıyla değiştirildi.
- **Kök neden (doğrulandı):** `Client::screen_time_cycle`, `ScreenTime` dışındaki her yanıtta (`UNAVAILABLE` dahil) `screen_time_supported = false` yapıyordu.
- **Düzeltme (yalnız helper; agent davranışı ve IPC değişmedi):**

  | Yanıt | Davranış |
  |---|---|
  | `ScreenTime` / `ActivityAck` | İşlenir; bekleme sıfırlanır. |
  | `UNAVAILABLE` | Geçici. Sonraki döngülerde yeniden sorulur; bekleme 1 sn'den başlar, her denemede iki katına çıkar, en çok 30 sn. Yoğun döngü yok. |
  | `UNKNOWN_COMMAND` | Eski agent protokolü; bu bağlantıda kalıcı olarak gönderilmez (önceki davranış korunur). |
  | Beklenmeyen hata kodu veya yük | `ClientError::Protocol`; destek sessizce kapatılmaz. Bağlantı mevcut yeniden bağlanma mekanizmasına bırakılır. |
  | Bağlantı kesintisi | Değişmedi; mevcut yeniden bağlanma. |

  - Durum sorgusu beklerken etkinlik raporu her döngüde gitmeye devam eder.
  - Arka plan helper'ı (`activity`) aynı sınıflandırmayı kullanır; rapor kabul edilmediğinde bağlantıyı `PING` ile canlı tutar.
- **Test süreç temizliği:** `screen_time_e2e.rs` ve `bridge_lifecycle.rs` içindeki `Agent` / `Bridge` yardımcılarına `Drop` eklendi.
  - Sonlandırır ve en çok 3 sn bekler; yalnız testin başlattığı süreç hedeflenir.
  - `failing_test_does_not_leave_child_processes_behind`: panikleyen bir testten sonra iki sürecin de kalmadığını doğrular.
- **Doğrulanmayan kısım (varsayım olarak kalır):** CI adımının askıda kalmasının nedeni yetim süreçlerin `tee` borusunu açık tutması. Yetim süreç artık kalmıyor (test edildi); ancak askıda kalmanın tam mekanizması CI'da ayrıca kanıtlanmadı.
- **Bilinen sınır:** Agent, `UNAVAILABLE` yanıtlarını bağlantının hata bütçesine (5) sayar. Motor ~16 sn'den uzun süre hazır olmazsa agent bağlantıyı kapatır ve helper yeniden bağlanır (mevcut mekanizma). Agent tarafı bu düzeltmede değiştirilmedi.
- **Testler:**
  - `crates/windows-session/tests/screen_time_client.rs`: 5 test (sahte agent).
  - `screen_time_e2e.rs`: 2 yeni test.
  - macOS'ta dosyanın tamamı 9/9 tekrar PASS.
  - Windows CI: yedi iş akışı PASS. Yayımlanmış helper ile 0/9, düzeltilmiş helper ile 5/5. Ayrıntı: [TASK-011](tasks.md).
- **Yolda bulunan test kusuru:** aynı dosyadaki uçtan uca testler Windows'ta tek adlandırılmış boruyu paylaşır. Paralel çalışınca birbirinin agent'ına bağlandılar; `SERIAL` kilidiyle sıraya sokuldu.

### NOTE-011 — `icacls /inheritance:r` test klasöründe devralınan tam denetim iznini bırakıyor; ACL testleri SDDL ile kurulmalı (P1.E.4)

- **Belirti (GitHub `windows-2022`, [çalıştırma 47940957667](https://github.com/mehmetakarim/Kindora/actions/runs/47940957667)):**
  - `%TEMP%` altında oluşturulan klasöre `icacls <klasör> /inheritance:r /grant:r *S-1-5-18:(OI)(CI)(F) … /L /Q` uygulandıktan sonra klasörün DACL'inde çalıştırıcı hesabı (`…-500`) için **tam denetim** izni duruyordu.
  - `restriction-control` klasörü `dir_insecure: writable_by_untrusted` ile reddetti; 12 Windows testinin 11'i başarısız oldu.
- **Değerlendirme:**
  - Ürün kodu doğru davrandı: güvenilmeyen bir kullanıcı SID'i klasöre yazabiliyordu.
  - Kusur test kurulumundaydı. `/grant:r` yalnız adı geçen kimliklerin izinlerini değiştirir; diğer açık izinler kalır. İznin tam kaynağı (devralmanın kapatılmaması mı, oluşturma anındaki açık izin mi) **ayrıca araştırılmadı** (varsayım).
- **Çözüm (doğrulandı, [çalıştırma 47941475151](https://github.com/mehmetakarim/Kindora/actions/runs/47941475151)):**
  - Testler sahibi ve DACL'i SDDL'den üretip `SetNamedSecurityInfoW` + `PROTECTED_DACL_SECURITY_INFORMATION` ile **birebir** yazar (`tests/windows_security.rs::set_security`); PowerShell tarafında `SetSecurityDescriptorSddlForm(…, 'Owner, Access')` + `[System.IO.Directory]::SetAccessControl`.
  - `icacls` yalnız mevcut güvenli tanımlayıcıya **izin eklemek** (`/grant`) ve sahip değiştirmek için kullanılır.
- **Not:** NULL DACL, `SetNamedSecurityInfoW` ile SDDL `D:NO_ACCESS_CONTROL` üzerinden kurulur; yalnız `WRITE_DAC` ile açılmış tanıtıcıda `SetSecurityInfo` `ERROR_ACCESS_DENIED` (5) döndürdü.

### BUG-013 — `engine_absent_defers_the_report_without_disabling_support` yük altında zamanlamaya bağlı başarısız (test kusuru, düzeltildi 2026-12-08)

- **Belirti:** macOS'ta `cargo test --workspace` sırasında bir kez `crates/windows-session/tests/screen_time_client.rs` içinde ikinci `report_cycle` `Deferred` yerine `NotReady` döndü; tek başına 8/8 tekrar PASS.
- **Kök neden:** test, ikinci çağrının 40 ms'lik yeniden deneme alt sınırının **içinde** yapıldığını varsayıyordu. Yük altında iki çağrı arasında 40 ms'den fazla geçebiliyor. Ürün davranışı doğrudur.
- **Çözüm:** bu test 500 ms alt sınırla çalışır (`fake_agent_with`). Ürün kodu değişmedi.

### NOTE-012 — LocalService veritabanını yönetici olarak yerinde açmak, agent'ın dosyayı yeniden açmasını engelleyebiliyor (P1.E.5A CI)

- **Belirti (GitHub `windows-2022`, [çalıştırma 47956221654](https://github.com/mehmetakarim/Kindora/actions/runs/47956221654)):**
  - Servis durmuşken CI betiği `C:\Windows\ServiceProfiles\LocalService\AppData\Local\Kindora\kindora.db` dosyasını yönetici olarak salt okunur açtı (içerik özeti için).
  - Sonraki servis başlangıcında agent `DB_UNAVAILABLE "unable to open database file"` yazdı, bellek içi çalıştı (`persistent=false`) ve kısıtlama özelliği `no_persistent_store` ile kapalı kaldı.
- **Değerlendirme:**
  - Agent güvenli yönde davrandı: ölçüm bellekte sürdü, kısıtlama uygulanmadı, dosya değiştirilmedi.
  - Olası neden (**varsayım, ayrıca kanıtlanmadı**): WAL kipindeki veritabanını açan yönetici süreci `-wal` / `-shm` dosyalarını kendi sahipliğiyle oluşturdu; veri klasörünün korumalı DACL'i yüzünden LocalService bu dosyaları açamadı.
- **Çözüm (doğrulandı, [çalıştırma 47957145103](https://github.com/mehmetakarim/Kindora/actions/runs/47957145103)):** betik veritabanını yerinde açmaz; dosyaları (`kindora.db`, varsa `-wal`, `-shm`) geçici klasöre kopyalayıp kopyayı inceler. Her servis başlangıcında `persistent=true` denetlenir.
- **Kullanım notu:** tanılama için gerçek cihazdaki veritabanı da **kopyalanarak** incelenmelidir.
- **Ek kanıt (2026-12-23, Lenovo kabul araçları, [çalıştırma 51365687029](https://github.com/mehmetakarim/Kindora/actions/runs/51365687029)):** yönetici betiğinin veri klasöründe **oluşturduğu** `-wal` / `-shm` dosyalarıyla agent `DB_UNAVAILABLE` → `persistent=false` verdi. Ölçülen tanımlayıcılar: agent'ın kendi dosyası `O:LS … (A;ID;FA;;;SY)(A;ID;FA;;;BA)(A;ID;FA;;;OW)`; yöneticinin oluşturduğu dosyanın sahibi Administrators'tı. Erişim **sahip** üzerinden (`OWNER RIGHTS`) geldiği için LocalService sahibi olmadığı dosyayı açamıyor: varsayım bu ölçümle tutarlı. Düzeltme (doğrulandı, [51366711100](https://github.com/mehmetakarim/Kindora/actions/runs/51366711100)): geri yükleme var olan dosyanın **üzerine** yazar; yeni oluşturmak zorunda kaldığı dosyaya veritabanı dosyasının sahibini ve o sahibe tam erişimi verir. Yalnız `windows-2022`'de ölçüldü; Lenovo'da NOT RUN.

### OBS-013 — `windows-bug012`: eski helper'la yeniden üretim adımı zamanlamaya bağlı (test kusuru giderildi, 2026-12-08)

- **Belirti:** [çalıştırma 47957945351](https://github.com/mehmetakarim/Kindora/actions/runs/47957945351) ilk denemede `FAILED: BUG-012 reproduced: old helper never shows screen time on that connection`; çıktı: `after gate snapshots=9 with_screen_time=1 connections=2`. Aynı commit'te yeniden çalıştırma ve bağımsız bir çalıştırma ([47960896394](https://github.com/mehmetakarim/Kindora/actions/runs/47960896394)) PASS (`with_screen_time=0 connections=1`).
- **Değerlendirme:**
  - Adım, **yayımlanmış** `p1d-windows-test.1` helper'ının hatayı gösterdiğini kanıtlamak içindir; düzeltilmiş helper'ı ölçmez.
  - Eski helper o turda bağlantıyı yenilemiş; yeni bağlantıda "desteklenmiyor" bayrağı sıfırlandığı için süreyi göstermiş. Bu, BUG-012 kaydındaki bilinen sınırla uyumludur (hata bağlantı ömrüyle sınırlıdır). Yeniden bağlanmanın nedeni **araştırılmadı** (varsayım: yavaş çalıştırıcıda eski helper'ın bağlantı zaman aşımı).
  - P1.E.5A değişikliğiyle ilişki bulunmadı: bayrak yokken agent'ın bu yolu değişmedi ve aynı commit 2/3 PASS verdi. İlişki olmadığı **kanıtlanmadı**.
- **İlk durum (2026-12-08, P1.E.5A):** açık. Öneri: betik, eski helper yeniden bağlandıysa (`connections > 1`) turu geçersiz sayıp yinelemeli. Değişiklik ayrı onayla yapılır.
- **Sağlamlaştırma (2026-12-08, kullanıcı onayıyla; yalnız `ci/bug012-bridge-race.ps1` ve iş akışı — ürün kodu ve BUG-012 düzeltmesi değişmedi):**
  - Her deneme bağlantı kanıtıyla sınıflandırılır: köprünün `link connected` olayları **ve** agent'ın kendi `client_connected` satırları (helper'ın beyanından bağımsız).
  - Tek bağlantı = geçerli ölçüm. Birden çok bağlantı (veya yetersiz örnek) = **geçersiz ölçüm**: deneme yinelenir, bölüm başına en çok 3 kez.
  - Yeniden üretim PASS: geçerli denemede eski helper hiç süre göstermez. Düzeltme PASS: geçerli denemede yeni helper aynı bağlantıda süreyi gösterir (5 tur). İki bölüm birbirinden bağımsız değerlendirilir.
  - Geçerli denemede yanlış sonuç = FAIL. Yineleme sınırı aşılırsa = INCONCLUSIVE. İkisi de PASS sayılmaz; betik çıkış kodu 1 verir.
  - Çıktıda her deneme için zaman aşımları, bağlantı sayıları, agent'ın bağlantı/kopma satırları (kopma nedeni dahil) ve köprünün bağlantı geçişleri yazılır; süreçler ve geçici klasör her koşulda temizlenir ve temizlik sonucu yazılır.
  - Sınıflandırma her çalıştırmada kayıtlı/sentetik gözlemlerle sınanır (ilk durum: bu kaydın başarısız çalıştırması → `INVALID`).
- **Mekanizmanın canlı doğrulaması (betiğin 0. bölümü):** eski helper süreci, agent'ın (kısaltılmış, 5 sn) boşta kalma süresinden uzun süre (9 sn) dondurulur; agent bağlantıyı `IdleTimeout` ile kapatır. Çözülen eski helper yeniden bağlanır ve **süreyi gösterir**; deneme `INVALID` sınıflandırılır. Böylece bu kaydın açıklaması ("bağlantı yenilenirse eski helper yeniden sorar") gerçek süreçlerde gösterildi ve sınıflandırma gerçek bir geçersiz denemede çalıştı.
- **Kanıt:** `windows-bug012` çalıştırmaları (hepsi tek denemede, yeniden çalıştırma yok):
  - Yalnız betik değişikliği, ürün kodu `936a16d` ile aynı (dal `wp-obs013`): [48024736747](https://github.com/mehmetakarim/Kindora/actions/runs/48024736747) ve [48024742730](https://github.com/mehmetakarim/Kindora/actions/runs/48024742730) (`8ac7267`) PASS; [48026857235](https://github.com/mehmetakarim/Kindora/actions/runs/48026857235) (`164e224`, 0. bölüm dahil) PASS. [48024748050](https://github.com/mehmetakarim/Kindora/actions/runs/48024748050) aynı eşzamanlılık grubunda bekleyen daha yeni çalıştırma yüzünden **iptal edildi** (sonuç değil).
  - P1.E.5B ürün koduyla (dal `wp-e5b`, `05de352`): [48024803398](https://github.com/mehmetakarim/Kindora/actions/runs/48024803398) PASS.
  - Geçerli denemelerde: eski helper 9 anlık görüntüde 0 süre, tek bağlantı; yeni helper 5/5 turda ~4,0 sn'de aynı bağlantıda süre. Kendiliğinden geçersiz deneme gözlenmedi.
  - 0. bölüm ([48026857235](https://github.com/mehmetakarim/Kindora/actions/runs/48026857235)): eski helper donduruldu → agent `outcome=IdleTimeout` → `connections: helper=2 agent=2`, `with_screen_time=1` → `INVALID`.
  - Ek tekrarlar (`164e224`, art arda, yeniden çalıştırma yok): [48028008663](https://github.com/mehmetakarim/Kindora/actions/runs/48028008663), [48029169161](https://github.com/mehmetakarim/Kindora/actions/runs/48029169161), [48030334164](https://github.com/mehmetakarim/Kindora/actions/runs/48030334164), [48031494293](https://github.com/mehmetakarim/Kindora/actions/runs/48031494293) PASS; `main` (`e1a3ae6`): [48028682706](https://github.com/mehmetakarim/Kindora/actions/runs/48028682706) PASS. Toplam: sağlamlaştırılmış betikle **9 çalıştırma, 9 PASS, 0 FAIL, 0 INCONCLUSIVE**; 0. bölüm 6 çalıştırmanın 6'sında aynı sonucu verdi (`connections=2`, süre gösterildi → `INVALID`).
  - Sınır: dokuz çalıştırma, ilk başarısızlığın oranını (önceki betikle 3'te 1) istatistiksel olarak dışlamaz; kanıtın gücü tekrar sayısından değil, mekanizmanın gösterilmesinden ve sınıflandırmanın gerçek geçersiz denemede çalışmasından gelir.
- **Doğrulanan / doğrulanmayan:**
  - **Doğrulandı:** başarısızlığın biçimi (iki bağlantı + süre gösterimi) eski helper'ın yeniden bağlanmasıyla birebir üretilebiliyor; bu durumda sonuç ürün düzeltmesi hakkında bilgi vermez.
  - **Doğrulanmadı:** ilk başarısız çalıştırmada eski helper'ın **neden** yeniden bağlandığı. O çalıştırma kopma nedenini kaydetmiyordu; kendiliğinden yeniden bağlanma sonraki çalıştırmalarda yinelenmedi. Yinelenirse neden artık çıktıda görünür (agent'ın `client_disconnected … outcome=…` satırı).
  - P1.E.5A ile ilişki: yine kanıtlanmadı; ancak betik değişikliği ürün kodu `936a16d` ile aynı olan ayrı bir dalda (`wp-obs013`) doğrulandı.
- **Durum:** test kusuru **giderildi**. Bu iş akışının tekrar çalıştırmaları test betiğinin kararlılığını ölçer; ürün kodunun doğrulaması değildir (o, BUG-012 testleri ve regresyon iş akışlarıyla yapılır).

### NOTE-013 — CI betiği köprü çıktısını aralıksız okumazsa köprü bloke olur (2026-12-08)

- **Belirti:** [windows-p1e5b 48024728123](https://github.com/mehmetakarim/Kindora/actions/runs/48024728123): `FAILED: bridge exits cleanly`. Agent kaydında köprü bağlantısı için `outcome=IdleTimeout requests=40 errors=0`.
- **Kök neden (betik):** betik başka denetimleri yaparken köprünün stdout'unu okumuyordu. Anonim boru doldu; köprü satır yazarken bloke oldu, agent'ı yoklayamadı (agent 30 sn sonra boşta bağlantıyı kapattı) ve stdin'in kapandığını fark edemedi.
- **Değerlendirme:** ürün davranışı beklenen yöndedir — köprü tek iş parçacıklı bir satır yazarıdır ve okuyucusu duran bir boruya yazamaz. Masaüstü uygulaması çıktıyı aralıksız okur; masaüstü çökerse işletim sistemi boruyu kapatır ve köprü çıkar. Okuyucusu **takılı kalan** (ölmeyen) bir masaüstünde köprünün bloke kalacağı bu gözlemden çıkarılabilir; ayrıca sınanmadı.
- **Çözüm (doğrulandı, [48026502815](https://github.com/mehmetakarim/Kindora/actions/runs/48026502815)):** betik köprünün stdout ve stderr'ini .NET olay işleyicisiyle (`Add-Type` ile derlenen küçük sınıf) sürekli kuyruğa alır. PowerShell 5.1'de betik bloğunu doğrudan olay işleyicisi yapmak güvenli değildir (çalışma alanı olmayan iş parçacığı).
- **İkinci betik kusuru ([48025519183](https://github.com/mehmetakarim/Kindora/actions/runs/48025519183)):** betik, `GET_SCREEN_TIME` günlük toplamının birkaç saniyede büyümesini bekliyordu. Motor süreyi girdi sınırı modeliyle **gecikmeli** atar; toplam o sürede sabit kalabilir. Denetim "motor hesaplamayı sürdürüyor, rapor kabul ediyor, depolama sağlıklı, toplam azalmıyor" olarak değiştirildi.
- **İlgili görev, dosya veya commit:** TASK-010 (E.5B); `ci/p1e5b-restriction-ipc.ps1`.

### OBS-014 — Windows boru taşıması, okuma zaman aşımı anında gelen baytları atıyordu (kök neden kanıtlandı, 2026-12-08)

- **Belirti:** bağlı bir helper kendiliğinden bir kez yeniden bağlanıyor. İlk görülen: [windows-bug012 48047901475](https://github.com/mehmetakarim/Kindora/actions/runs/48047901475) (`7617176`), `bridge_shows_screen_time_after_a_delayed_engine_start`: `köprü yeniden bağlanmadan kurtarmalıydı — left: 2, right: 1`. O çalıştırmada kopma nedeni kaydedilmemişti. OBS-013'teki ilk olay da aynı biçimdeydi.
- **Kök neden (kanıtlandı):** `crates/ipc-protocol/src/transport/windows_pipe.rs` → `PipeStream::overlapped_io`. Okuma zaman aşımına uğrayınca bekleyen işlem `CancelIoEx` ile iptal ediliyor ve sonuç ne olursa olsun `TimedOut` dönülüyordu. Veri, bekleme süresinin dolması ile iptal çağrısı **arasında** gelirse okuma başarıyla tamamlanmıştır ve baytlar borudan çıkmıştır; kod bunları atıyordu.
  - Agent tarafında: bir isteğin 4 baytlık uzunluk başlığı kaybolur → agent sonraki baytları (JSON gövdesinin başı) uzunluk sanar → `MESSAGE_TOO_LARGE` yanıtlar ve bağlantıyı kapatır (`outcome=MessageTooLarge`).
  - Helper tarafında: `message_id` taşımayan bu yanıt `protocol: response message_id mismatch` olur → bağlantı yenilenir.
  - Zaman aşımı, bağlantı hata bütçesi veya motorun geç başlaması **değildir**.
- **Kanıtlar** (dal `wp-obs014`, çalıştırma [48080236741](https://github.com/mehmetakarim/Kindora/actions/runs/48080236741)):
  1. **Ham boru** (`ipc-protocol/tests/windows_pipe_timeout_race.rs`): okuma zaman aşımı sıfıra indirilince 80 000 bayttan ~11 000'i (%14) kayboldu (üç turda 11 116 / 10 820 / 11 720). Aynı testin kontrolü (zaman aşımı hiç dolmuyor) kayıpsız.
  2. **Gerçek bağlantı kodu** (`windows-agent/tests/windows_pipe_timeout_race.rs`, gerçek `serve_connection`): 13. istekte `agent_outcome=MessageTooLarge`, istemci `message_id=None error=MessageTooLarge` aldı.
  3. **Doğal olay yakalandı:** BUG-012 yarış testi 6 × 70 = 420 kez çalıştırıldı; 1 başarısızlık (2. parça, 66. tekrar). Tanılama dökümü: agent `client_disconnected … outcome=MessageTooLarge requests=15 errors=4`, köprü `bridge_link state=Disconnected reason="protocol: response message_id mismatch"`, kopma kapı açıldıktan 2,0 sn sonra, hata bütçesi dolmadan (4 < 5), zaman aşımı olmadan.
  4. **E.6B.0 uçtan uca çalıştırması** ([48085786249](https://github.com/mehmetakarim/Kindora/actions/runs/48085786249)): 60 sn içinde iki kez `outcome=MessageTooLarge` (biri gözetmenin, biri ekran sürecinin bağlantısında); ikincisi pencerenin gereksiz kapanmasına yol açtı.
- **Neden "nadir" değil:** agent 500 ms'de bir yoklar; helper'lar bunun tam katı aralıklarla (köprü 2 sn, ekran 1 sn, arka plan 5 sn) soruyor. İstek, agent'ın bir zaman aşımının dolduğu ana denk gelmeye yatkın. (Çıkarım; ölçülen: köprüde 420'de 1, saniyede bir sorgulayan iki bağlantıda bir dakikada 2.)
- **Sıklık (düzeltmesiz):** köprü yarış testinde 420'de 1.
- **Düzeltme:** iptalden sonra `GetOverlappedResult` başarılıysa ve bayt aktarıldıysa sonuç aynen döndürülür (8 satır). Zaman aşımı süreleri, bağlantı yaşam döngüsü, protokol ve yetkilendirme **değişmez**.
  - Doğrulama (dal `wp-obs014-fix`, [48080907144](https://github.com/mehmetakarim/Kindora/actions/runs/48080907144)): ham boru 3 × 80 000 bayt kayıpsız; gerçek bağlantı 5 000 / 5 000 istek yanıtlandı; yarış testi 420 / 420 geçti.
  - **Durum:** **uygulandı** — kullanıcı onayıyla (2026-12-08), E.6B.0'dan ayrı commit olarak. İki taşıma testi artık her çalıştırmada koşar (`windows-bug012` iş akışında ayrı adım).
- **Tanılama (kalıcı, yalnız test):** `crates/windows-agent/tests/screen_time_e2e.rs` artık agent ve köprünün stderr çıktısını ve köprü olaylarını zaman damgasıyla topluyor (borular ayrı iş parçacıklarında sürekli boşaltılır); test başarısız olursa bağlantı sayısı, her kopmanın agent sonucu ve köprü nedeni ile sınıflandırması yazdırılıyor. Testin kabul koşulu gevşetilmedi; agent kaydıyla ek doğrulama eklendi.
- **Kontrollü durumlar (aynı dosya):**
  - Motorun gecikmeli başlaması ve bağlantı kapanmadan `UNAVAILABLE` → geçerli kullanım süresi: mevcut yarış testi (geçiyor).
  - Bağlantıyı agent kapatır: motor hiç başlamazsa 5. hatada `TooManyErrors` (ölçülen ≈ 16,3 sn) → sınıflandırma `agent_error_budget`.
  - Bağlantıyı helper bırakır: agent 7 sn dondurulur → köprü `response timeout`, agent `Broken("io error: broken pipe")` → sınıflandırma `helper_response_timeout`.
  - Yanıtın zaman aşımı eşiğine denk gelmesi: yukarıdaki iki taşıma testi.
- **Kanıtlanmayan:** ilk olayın (48047901475) nedeni doğrudan kanıtlanamaz (kayıt yok). Aynı test, aynı belirti ve yakalanan olayın imzası bu kusuru gösteriyor; başka bir neden görülmedi.
- **Sınanmayan:** aynı yarışın helper'ın 3 sn'lik yanıt okumasında (yanıt tam 3. saniyede gelirse) oluşması — aynı kod yolu, ayrıca ölçülmedi.
- **İlgili görev, dosya veya commit:** TASK-011, TASK-010; `crates/ipc-protocol/src/transport/windows_pipe.rs`, `crates/windows-agent/tests/screen_time_e2e.rs`, `crates/ipc-protocol/tests/windows_pipe_timeout_race.rs`, `crates/windows-agent/tests/windows_pipe_timeout_race.rs`.

### BUG-014 — `single_reporter_lifecycle_and_no_double_counting` motor geç başlayınca başarısız (`windows-p1e5a`; test kusuru, düzeltildi 2026-12-09)

- **Belirti:** yalnız belge değiştiren `0f5ce3e` commit'inde `windows-p1e5a` ([48116610653](https://github.com/mehmetakarim/Kindora/actions/runs/48116610653)) "Agent birim ve çalışma zamanı testleri" adımında düştü: `screen_time::tests::single_reporter_lifecycle_and_no_double_counting`, `crates\windows-agent\src\screen_time.rs:850` — `reporter=bg` beklemesi 5 sn'de dolmadı. Aynı çalıştırmadaki diğer 11 iş akışı PASS; aynı kod bir önceki commit'te (`f77dd32`, [48112024841](https://github.com/mehmetakarim/Kindora/actions/runs/48112024841)) PASS.
- **Kök neden (test kusuru):** test, `start()` döner dönmez raporları gönderip raporlayıcının durumda görünmesini bekliyordu ve `report_fresh_for` değerini 600 ms'ye indiriyordu. Motor iş parçacığı ilk adımını atmadan önce veri klasörünü hazırlar ve SQLite dosyasını açar. Bu açılış 600 ms'den uzun sürerse ilk adımın `housekeeping` çağrısı, **o ana dek tazeliğini yitirmiş** raporu görür ve yeri `stale` diye boşaltır; test bir daha rapor göndermediği için bekleme dolar.
- **Kanıt:**
  - Başarısız çalıştırma: klasör adı `…379996` (test başlangıcı), ilk olay kaydı `…383210` — motor **3 214 ms** sonra ilk adımını attı ve aynı milisaniyede `REPORTER_ACQUIRED`, `REPORTER_TAKEOVER`, `REPORTER_RELEASED reason=stale` yazdı.
  - Başarılı çalıştırmalar (48112024841, 48090465751): aynı fark **66–82 ms**; `stale` yok.
  - Deterministik yeniden üretim: eski test, motor başlangıcı `start_gate` ile 1 sn geciktirilince yerelde **aynı olay dizisi ve aynı panik** ile düşüyor (3 olay aynı milisaniyede, `reporter=bg`, 5,02 sn).
  - Kalıcı test: `a_report_older_than_freshness_at_engine_start_is_released` — motor kapısı açılmadan gönderilen rapor tazeliğini yitirince ilk adımda yer boşalır, sonraki rapor yeri yeniden alır.
- **Ürün etkisi yok:** eski raporu ölçüm saymamak doğru davranıştır ([ADR-0014](decisions/0014-yerel-kullanim-suresi-motoru.md)). Üretimde tazelik 15 sn'dir ve helper sürekli rapor gönderir; boşalan yer bir sonraki raporla geri alınır. Ürün kodu değişmedi.
- **Uygulanan çözüm (yalnız test):** test, ilk raporu göndermeden önce motorun ilk adımını (yayımlanmış durum) en çok 30 sn bekler; beklerken gerçek helper gibi raporlamayı sürdürür (yenileme olay üretmez, sayım beklentileri değişmedi).
- **Kanıtlanmayan:** SQLite açılışının o çalıştırmada neden 3,2 sn sürdüğü (runner G/Ç yükü varsayımı; ölçülmedi). [BUG-006](#bug-006--runtime_persists_and_reports_only_from_console_session-windows-cida-zamanlamaya-bağlı-başarısız) aynı gecikmenin başka bir testteki belirtisiydi.
- **Kalan zamanlama varsayımı:** test iş parçacığı beklerken 600 ms'den uzun durdurulursa (motor çalışırken) yer yine `stale` olur ve olay sayımı tutmaz; bu durumda hata iletisi sayımı gösterir. Görülmedi.
- **Doğrulama yöntemi:** yerelde eski testin geciktirilmiş başlangıçla düşmesi ve yeni testlerin geçmesi; Windows CI sonuçları [TASK-010](tasks.md) içinde. Tekrar çalıştırmanın geçmesi kök neden kanıtı sayılmadı.
- **İlgili görev, dosya veya commit:** TASK-010 (P1.E.6B.0A); `crates/windows-agent/src/screen_time.rs`.

### OBS-015 — Süre tam vaktinde bitti, neden etiketi `expired` yerine `hard_deadline` oldu (`windows-p1e5b`; test beklentisi daraltıldı, 2026-12-09)

- **Belirti:** E.6B.0A doğrulama dalında `windows-p1e5b` ([48262063159](https://github.com/mehmetakarim/Kindora/actions/runs/48262063159)) "7. Time expired -> FREE" adımında düştü: durum doğru biçimde `FREE` oldu, ama `last_release_reason` `expired` değil `hard_deadline` idi. Önceki 11 çalıştırma PASS. Bu aşamanın değişiklikleriyle ilgisi yoktur (agent kısıtlama kodu değişmedi).
- **Kök neden:** son tarih `uygulama anı + süre` olarak hesaplanır; tüketim **monoton** saatle, son tarih **duvar** saatiyle ölçülür ([ADR-0016 §13](decisions/0016-yerel-kindora-kisitlamasi-poc.md)). İki koşul aynı ana denk gelir; makine önce tüketimi denetler. Milisaniyeye yuvarlama yüzünden monoton saat 1 ms geride kalırsa tüketim koşulu sağlanmaz, duvar saati koşulu sağlanır.
- **Kanıt:** agent kaydı `RESTRICTION_RELEASED reason=hard_deadline consumed_ms=39999` (istenen 40 000 ms). Deterministik birim testi: `s06b_a_mono_clock_one_ms_behind_at_the_deadline_releases_as_hard_deadline` (duvar +1000 ms, monoton +999 ms → `HardDeadlineReached`; ikisi eşitken `Expired`).
- **Etki:** kısıtlama **vaktinde** kalkar; yalnız tanılama etiketi farklıdır. `hard_deadline` belgelerde fail-open nedeni sayıldığı için normal bir bitiş ara sıra öyle görünür.
- **Uygulanan çözüm (yalnız test):** `ci/p1e5b-restriction-ipc.ps1` ve `ci/p1e5a-agent-restriction.ps1`, `hard_deadline` etiketini **yalnız** sürenin tamamına yakını tüketilmişse (son 500 ms) kabul eder. Ürün kodu değişmedi.
- **Yineleme (2026-12-25, `main` `77f95fd`, `windows-p1e6b2` [51786426310](https://github.com/mehmetakarim/Kindora/actions/runs/51786426310)):** aynı etiket bu kez Rust testinde görüldü (`restriction_runtime.rs`, `agent_thread_publishes_disabled_free_restricted_and_free_again`; `consumed_ms=2999` / 3000). Test yalnız `expired` bekliyordu; iki etiketi de kabul edecek biçimde düzeltildi (yalnız test). Etiket semantiği önerisi hâlâ uygulanmadı.
- **Açık karar (ürün):** makinenin bu sınırda `expired` demesi istenirse `crates/restriction` durum makinesi değişir (E.2 kapsamı); bu aşamada **yapılmadı**.
- **Karar notu (E.6B.0B, 2026-12-09) — semantik karşılaştırması; kod değişmedi:**
  - İstenen semantik: tüketilen süre bitmişse `expired`; **yalnız** mutlak duvar saati üst sınırı nedeniyle kalkıyorsa `hard_deadline`.
  - Mevcut sözleşme (`crates/restriction/src/machine.rs`, ADR-0016 §3): önce `consumed_ms >= requested_ms` → `Expired`, sonra `wall_ms >= hard_deadline` → `HardDeadlineReached`. Yani sıra zaten "önce tüketim"dir ve iki koşul **kesin** eşiklerle ayrılır. Sorun sırada değil, sınırda: normal bir bitişte iki koşul aynı ana düşer ve tüketim, ayrı saatten milisaniyeye yuvarlandığı için 1 ms eksik kalabilir.
  - İstenen semantikle fark: "tüketim bitti" ifadesi yuvarlama payını içermiyor. Tüketimin 39 999 / 40 000 ms olduğu bitiş, istenen anlamda `expired`'dır; makine `hard_deadline` der.
  - **Öneri (ayrı onay; E.2 kapsamı):** duvar saati sınırına ulaşıldığında kalan bütçe küçük bir paydan azsa (`requested_ms − consumed_ms ≤ ε`) neden `expired` olsun; aksi hâlde `hard_deadline`. `ε` için öneri: bir adım aralığından küçük, saat yuvarlamasından büyük sabit bir değer (ör. 50 ms). Değişiklik yalnız **neden etiketini** etkiler: kısıtlamanın kalkma anı, süresi ve fail-open davranışı aynı kalır.
  - Değerlendirilen diğer yollar: (a) hiçbir şeyi değiştirmemek ve `hard_deadline` + neredeyse tam tüketimin normal bitiş olduğunu belgelemek (bugünkü durum; tanılamayı okuyan yanılabilir); (b) koşulların sırasını değiştirmek (sorunu çözmez; uykudan sonra gerçek `hard_deadline` durumlarını `expired` gösterme riski yok ama kazanç da yok); (c) iki saati tek örneklemeden türetmek (zaman modelinin §3'teki bağımsızlık gerekçesini zayıflatır) — önerilmez.
  - Kabul edilirse gereken testler: `s06b` beklentisinin `Expired`'a dönmesi; `ε` sınırının iki yanı; uykudan sonra bütçesi kalan gerçek `hard_deadline` durumunun etiketini koruması; CI betiklerindeki geçici kabulün (son 500 ms) kaldırılması.
- **Doğrulama yöntemi:** birim testi; Windows CI sonuçları [TASK-010](tasks.md) içinde. Tekrar çalıştırmanın geçmesi kanıt sayılmadı.
- **İlgili görev, dosya veya commit:** TASK-010; `crates/restriction/src/machine.rs`, `crates/restriction/tests/scenarios.rs`, `ci/p1e5a-agent-restriction.ps1`, `ci/p1e5b-restriction-ipc.ps1`.

### OBS-016 — Dış watchdog 60 dakikalık çalıştırmada bir ekran sürecini `ui_stalled` ile sonlandırdı (tarihsel kök neden kanıtlanmadı; sağlamlaştırma E.6B.0B'de uygulandı, 2026-12-09)

- **Belirti:** `windows-p1e6b0a-soak` ilk 60 dakikalık çalıştırmasında ([48262938232](https://github.com/mehmetakarim/Kindora/actions/runs/48262938232), `01046d1`) 12 kısıtlamanın 11.'sinde gözetmen, ekran sürecini (PID 6056) pencere açıldıktan ≈ 101 sn sonra `surface_process_killed reason=ui_stalled code=1` ile sonlandırdı; 2,0 sn sonra yeni süreç başladı ve pencere 2,2 sn sonra yeniden göründü. Kısıtlama boyunca agent durumu değişmedi.
- **Bilinenler (kayıttan):**
  - Kalp atışları kesilmedi: olayın olduğu 30 sn'lik dilimde 55 kalp atışı alındı (beklenen 60; eksik ≈ 5'in ≈ 4'ü yeniden başlatma boşluğu). Yani ekran sürecinin **yoklama iş parçacığı çalışıyordu**; yalnız UI iş parçacığının bildirdiği "son UI adımı" yaşı 3 sn eşiğini aştı.
  - Reddedilen kalp atışı 0; agent bağlantısı ve doğrulama sağlam; test hiçbir takılma enjekte etmedi (`--dev-surface-stall-ui` işaret dosyası yok).
  - Etki: pencere ≈ 2 sn kayboldu ve geri geldi (fail-open yönü; takılı ekran yok).
- **Bilinmeyen:** UI iş parçacığının neden 3 sn'den uzun adım atmadığı. O çalıştırmada öldürme anındaki kalp atışı değerleri ve UI adım süreleri kaydedilmiyordu.
- **Kanıtlanmamış varsayımlar:** (a) UI adımındaki dosya sistemi çağrısı (her 200 ms'de takılma işaret dosyasının `exists()` denetimi) veya kayıt yazarken tutulan denetleyici kilidi runner G/Ç duraklamasında bloke oldu ([BUG-014](#bug-014--single_reporter_lifecycle_and_no_double_counting-motor-geç-başlayınca-başarısız-windows-p1e5a-test-kusuru-düzeltildi-2026-12-09)'te aynı runner türünde 3,2 sn'lik SQLite açılışı ölçüldü); (b) sanal makinenin kısa süre durdurulması (bu durumda yoklama iş parçacığının da durması beklenirdi — kalp atışı sayısı bunu desteklemiyor); (c) `WM_TIMER` iletilerinin gecikmesi. Hiçbiri ölçülmedi.
- **Eklenen tanılama (davranış değişmedi):** `surface_process_killed` artık son kalp atışının değerlerini (`seq`, yaş, görünürlük, UI yaşı, kanıt yaşı) yazar; ekran süreci 1 sn'yi aşan her UI adım boşluğunu evrelerine ayırarak (`surface_ui_gap gap_ms since_prev_tick_ms stall_check_ms lock_ms`) kaydeder. Dayanıklılık betiği her öldürmenin ±15 sn'lik kayıtlarını basar.
- **Yeniden üretilemedi:** tanılamalı ikinci 60 dakikalık çalıştırmada ([48274121272](https://github.com/mehmetakarim/Kindora/actions/runs/48274121272), `bd9d9af`) 12 kısıtlamada 0 öldürme, 1 sn'yi aşan 0 UI boşluğu. Üçüncü çalıştırmada (`main` `3d88b2f`, [48289538776](https://github.com/mehmetakarim/Kindora/actions/runs/48289538776)) da 0 öldürme, 0 boşluk. Sıklık: 36 kısıtlamada (≈ 144 dk pencere süresi) 1. **Tekrar çalıştırmanın geçmesi kök neden kanıtı değildir; gözlem açık kalır.**
- **Neden önemli:** eşik (3 sn) ve tek atışlık karar E.6B.0'da normal boyutlu pencere için seçildi. Tam boyutlu pencerede (E.6B.1) aynı olay ekranın ≈ 2 sn kaybolması demektir; `TOPMOST` aşamasında ise watchdog'un asıl görevi takılı ekranı kaldırmaktır — eşiği nedenini bilmeden gevşetmek o güvenceyi zayıflatır. Eşik bu aşamada **değiştirilmedi**.
- **Öneri:** E.6B.1'den önce nedenin tanılamayla yakalanması (daha fazla çalıştırma) veya UI adımından dosya sistemi çağrısının çıkarılması (DEV takılma bayrağı yalnız başlangıçta okunur / ayrı iş parçacığında izlenir) ve ardından yeniden ölçüm. İkincisi ürün kodu değişikliğidir; bu aşamada yapılmadı.
- **İlgili görev, dosya veya commit:** TASK-010 (P1.E.6B.0A); `crates/windows-session/src/surface/{win32,supervisor}.rs`, `ci/p1e6b0a-endurance.ps1`.

#### OBS-016 — E.6B.0B güncellemesi (2026-12-09): gözlem, hipotez, düzeltme ve doğrulama ayrı tutulur

**1. Gözlem (değişmedi; tek olay).** Yukarıdaki olay: 36 kısıtlamada 1 kez, enjeksiyon yokken `ui_stalled`. Kalp atışları sürüyordu; UI iş parçacığının bildirdiği yaş 3 sn'yi aştı. O çalıştırmada UI adım süreleri kaydedilmiyordu.

**2. Kod incelemesiyle doğrulanan olgular (olayın nedeni olduklarını göstermez).**
- Dayanıklılık betiği (bütün CI betikleri gibi) helper'ı `--dev-surface-stall-ui <dosya>` ile başlatıyordu. Bu yüzden UI iş parçacığı **her 200 ms'de bir dosya sistemi çağrısı** (`path.exists()`) yapıyordu. Bayrak verilmeyen bir kurulumda bu çağrı yoktur.
- Sorgu iş parçacığı 30 sn'de bir, **denetleyici kilidini tutarken** kayıt dosyasına yazıyordu; UI adımı aynı kilidi alır.
- "UI yaşı" yalnız zamanlayıcı adımında güncelleniyordu: düşük öncelikli `WM_TIMER` iletisinin gecikmesi ile döngünün takılması aynı görünüyordu.

**3. Hipotezler (hiçbiri kanıtlanmadı).**

| Hipotez | Lehine | Aleyhine / eksik |
|---|---|---|
| (a) UI adımındaki dosya denetimi bloke oldu | Çağrı o çalıştırmada UI iş parçacığındaydı; aynı runner türünde 3,2 sn'lik dosya açılışı ölçüldü (BUG-014) | Olay anında ölçüm yok; yeniden üretilemedi |
| (b) Kilit altında kayıt yazımı UI'yi bekletti | Kod yolu vardı | Zamanlama uymuyor: sayaç kaydı ≈ 30,4 sn'de bir yazılıyordu; olaydan önceki yazım takılmanın başlangıcından ≈ 6 sn önceye düşüyor (tahmini; o sürecin kayıt satırları elde yok) |
| (c) `WM_TIMER` gecikti, döngü sağlıklıydı | Ölçüm bunu ayırt edemiyordu | Kanıt yok |
| (d) Sanal makine duraklaması | — | Kalp atışı iş parçacığı çalışmaya devam etti |

**4. Düzeltme (E.6B.0B; eşik değişmedi).**
- DEV takılma işaret dosyalarını yalnız ayrı bir iş parçacığı (`surface-dev-flags`) okur; UI ve sorgu iş parçacıkları yalnız atomik okur. Bayrak verilmezse iş parçacığı başlatılmaz; üretimde ek iş parçacığı ve dosya yoklaması yoktur.
- Sayaç kaydı kilit bırakıldıktan sonra yazılır; 1 sn'yi aşan adım boşluğunun kaydını sorgu iş parçacığı yazar.
- UI yaşı ileti döngüsünün canlılığını ölçer (herhangi bir ileti); zamanlayıcı adımlarının dağılımı ayrıca kaydedilir.
- Gözetmen en uzun kalp atışı aralığını ve en yüksek UI yaşını kaydeder.
- Sınıflandırma tablosu ve kalan riskler: [ADR-0016 §22](decisions/0016-yerel-kindora-kisitlamasi-poc.md).

**5. Doğrulama (sonuçlar [TASK-010](tasks.md) E.6B.0B bloğunda).**
- Yanlış pozitif ve gerçek pozitif **ayrı testlerle**: `surface_window.rs` (`a_stalled_diagnostics_thread_does_not_stall_the_ui`, `a_really_stalled_ui_loop_is_reported_as_stalled`, `a_healthy_ui_loop_keeps_ticking_without_gaps`), `surface_supervisor.rs` (`a_healthy_ui_is_never_killed_and_the_worst_values_are_recorded`), `ci/p1e6b0b-watchdog.ps1` (on senaryo, gerçek LocalService servisi).
- Üç bağımsız 60 dakikalık çalıştırma: üçü de PASS — watchdog öldürmesi 0, 1 sn'yi aşan UI boşluğu 0, en uzun adım aralığı 435 ms, en yüksek UI yaşı 297 ms, en uzun kalp atışı aralığı 503 ms.
- **Durum:** sağlamlaştırma doğrulandı; **tarihsel kök neden kanıtlanmadı**. Üç temiz çalıştırma bunu kanıtlamaz: düzeltmeden önce de üç çalıştırmanın ikisi temizdi.

**Test ortamı notu.** Kullanım süresi son girdiden sınıflandırılır: girdi gelmeyen süre, yeni girdi veya boşta eşiği gelene dek **beklemede** kalır (ADR-0014). CI'da klavye/fare yoktur; kullanım sürekliliği ölçen betikler benzetilmiş girdi üretmelidir (`ci/p1e6b0b-watchdog.ps1` bunu ayrı bir süreçle yapar). İlk denemede bu eksikti ve 44 sn'de +0 sn ölçüldü; ürün hatası değildir.

### NOTE-014 — Askıya alınmış sürecin penceresi için Windows hayalet pencere oluşturmadı (P1.E.6B.1, 2026-12-23)

- **Gözlem:** `ci/p1e6b1-recovery-gate.ps1` gözetmeni ve ekran sürecini birlikte askıya aldı (`NtSuspendProcess`). 16 sn boyunca pencereye ileti soruldu (`SendMessageTimeout`); `IsHungAppWindow` **0** döndü, `Ghost` sınıfında pencere **oluşmadı**. Normal ve tam boyutlu pencerede aynı ([51293607436](https://github.com/mehmetakarim/Kindora/actions/runs/51293607436), [51291045998](https://github.com/mehmetakarim/Kindora/actions/runs/51291045998)).
- **Anlamı:** birlikte donma senaryosunda "yanıt vermeyen pencereyi kapat" yolu bir kurtarma güvencesi **değildir**. ADR-0016 §21'de bu davranış "ölçülmedi" diye kayıtlıydı; artık ölçüldü ve olumsuz.
- **Çalışan yollar (CI'da ölçüldü):** başka pencere üste gelir; Görev Yöneticisi başlar; donmuş ekran sürecini **veya** donmuş helper'ı sonlandırmak pencereyi < 100 ms'de kaldırır; sistemin `EndTask` çağrısı da kaldırır.
- **Bilinmeyen:** süreç askıda değil de UI iş parçacığı bir çağrıda takılıyken (iş parçacığı çalışıyor) hayalet pencerenin oluşup oluşmadığı; pencerenin `WS_EX_NOACTIVATE` olmasının etkisi; gerçek konsolda bir kişinin deneyimi. Hepsi NOT RUN.
- **İlgili:** TASK-010 (P1.E.6B.1); ADR-0016 §23.1.

### NOTE-015 — Ekran süreci E.6B.1'e kadar DPI farkında değildi; ölçekli ekranda koordinatlar sanallaştırılıyordu (P1.E.6B.2, 2026-12-23)

- **Gözlem (kod incelemesi):** `kindora-helper.exe` bildirim (manifest) taşımaz ve E.6B.1'e kadar DPI farkındalığı ayarlamıyordu. Böyle bir süreçte Windows, %100 dışındaki ölçekte koordinatları sanallaştırır ve çizimi büyütür: %125 ekranda `SPI_GETWORKAREA` 2560×1540 yerine 2048×1232 bildirir; pencere yine çalışma alanını kaplar ama metin bulanık çizilir. Farklı ölçekli iki monitörde koordinatlar birincil monitörün ölçeğine göre sanallaştırılır.
- **Düzeltme (E.6B.2):** ekran süreci, pencere oluşturmadan önce Per-Monitor v2 farkındalığını ayarlar (`surface/win32.rs::ensure_dpi_awareness`). Koordinatlar gerçek pikseldir; monitör DPI'ı `GetDpiForMonitor` ile okunur; `WM_DPICHANGED` işlenir.
- **Sonuç:** operatörün bildirdiği Lenovo L1 / L2 sonuçları (2560×1600 @%125) **eski, DPI farkında olmayan** davranışla alındı. E.6B.2 ikilileriyle tek monitör kipleri de yeniden ölçülmelidir.
- **Kanıt sınırı:** CI runner'ı %100 ölçektedir; farkındalığın ayarlandığı kayıttan doğrulandı (`dpi_awareness=per_monitor_v2`), gerçek ölçekte çizim **NOT RUN**.
- **İlgili:** TASK-010 (P1.E.6B.2); ADR-0016 §24.5.

### NOTE-016 — Monitör düzeni CI'da benzetilir; benzetimin kanıtladığı ve kanıtlamadığı (P1.E.6B.2, 2026-12-23)

- **Durum:** GitHub `windows-2022` runner'ında tek sanal ekran vardır (1024×768). Sanal ekran sürücüsü kurmak dışarıdan ikili indirip çalıştırmayı gerektirir; yapılmadı.
- **Yöntem:** `--dev-surface-display-file` (yalnız DEV/CI) monitör listesini dosyadan verir; "monitörler" gerçek çalışma alanının parçalarıdır. Yalnız listenin **kaynağı** değişir; pencereler, Win32 çağrıları ve süreçler gerçektir.
- **Gerçek olarak ölçülebilenler:** çalışma alanı değişikliği (`SPI_SETWORKAREA` + `SPIF_SENDCHANGE` → `WM_SETTINGCHANGE`, 161 ms) ve çözünürlük değişikliği (`ChangeDisplaySettingsEx`, kaydetmeden; runner 1024×768 → 800×600'ü kabul etti → `WM_DISPLAYCHANGE`, 343 ms).
- **Kanıtlanmayan:** gerçek ikinci monitörde ileti sırası, tak-çıkar sırasında Windows'un pencereleri kendiliğinden taşıması, gerçek ölçekte çizim. Bunlar yalnız gerçek donanımda kabul edilebilir.
- **Test notu:** yerleşim sayaçları pencereler taşındıktan hemen **sonra** artar; pencerelerin konumunu bekleyip sayacı beklemeden okuyan test ara sıra bir eksik görür ([51425404059](https://github.com/mehmetakarim/Kindora/actions/runs/51425404059) FAIL; test düzeltildi, ürün kodu değişmedi).
- **İlgili:** TASK-010 (P1.E.6B.2); ADR-0016 §24.6.

### NOTE-017 — Yerel Supabase imajları dahili diski doldurdu; Docker salt okunura düştü (P2.B, 2026-12-28)

- **Olay:** geliştirme Mac'inde ilk `supabase start` birkaç GB imaj indirirken **dahili** disk doldu (projenin bulunduğu harici diskte yer vardı). Docker'ın iç dosya sistemi salt okunura düştü, Docker komutları askıda kaldı. Makine sonradan yeniden başladı; yeniden başlamanın nedeni belirlenmedi.
- **Ders:** Docker verisi projenin diskinde değil dahili disktedir; `df -h /` ile bakılmadan yığın başlatılmaz. Askıda kalan Docker, `supabase status` çağıran testleri de askıda bırakır.
- **Seçilen yol:** veritabanı, Auth ve uçtan uca testler `cloud-p2b` iş akışında çalışır; yerelde Docker gerekmez.

### BUG-015 — TPM'siz bilgisayarda "anahtar yok" ayırt edilemiyordu (P2.B, 2026-12-28, düzeltildi)

- **Kanıt:** `windows-p2b` [52222857796](https://github.com/mehmetakarim/Kindora/actions/runs/52222857796) — silinen anahtar `key_not_found` yerine `key_open_failed` döndürdü.
- **Neden:** iki sağlayıcı da "yok" demeden yokluk kabul edilmiyordu; TPM sağlayıcısı TPM yokken başka bir hata döndürür. Sonuç: silme yinelenemez, kaybolan anahtar algılanmazdı.
- **Düzeltme:** anahtarı oluşturan sağlayıcı anahtar adına yazılır (`tpm:` / `sw:`) ve yalnız ona sorulur. Geçici TPM hatası eşleştirmeyi yine kaldırmaz.

### OBS-017 — Yeni açılan iki pencereden biri 1 saniyede yanıt vermedi (`windows-p1e6a`; tek gözlem, kök neden belirlenmedi, 2026-12-28)

- **Gözlem:** `main` `de1edf5`, [52275598306](https://github.com/mehmetakarim/Kindora/actions/runs/52275598306) 1. deneme: `all_monitors_opens_one_harmless_window_per_work_area`, `surface_window.rs:840`, `responds(…, 1000 ms)` yanlış döndü.
- **Kanıt:** pencereler 21,7 µs içinde doğru yerde bulundu; sonra UI döngüsü 3 542 ms'de yalnız 10 adım attı (200 ms aralıkla ~17 beklenir). Kısa bir UI takılmasıyla uyumludur; takılmanın nedeni kayıttan çıkarılamıyor. 3 sn'lik `ui_stalled` eşiği aşılmadı.
- **Karşı kanıt:** test aynı commit'te beş başka iş akışında ve 2. denemede (6 / 6) geçti. P2.B `crates/windows-session/src` içinde yalnız `main.rs`'e 7 satır ekledi; pencere kodu değişmedi.
- **Karar:** kod ve test beklentisi değiştirilmedi. Yinelenirse UI adımlarının zaman damgaları kaydedilerek incelenir.
