# Kindora — Görevler

Görevlerin yürütülme, doğrulama ve yayın durumu. Ürün gereksinim envanteri (MVP-01…MVP-18) ve teknik kapılar (GATE A–E) [KINDORA_PROJECT_CONTEXT.md §16–§17](../design/KINDORA_PROJECT_CONTEXT.md#16-mvp-işlevsel-kabul-kapsamı) içindedir; bunlar görev **değildir**, kullanıcı onayıyla görevlere dönüştürülür.

**Durum değerleri:** Bekliyor · Devam ediyor · Engellendi · Tamamlandı · İptal
**Doğrulama değerleri:** PASS · CONDITIONAL PASS · FAIL · NOT RUN (`NOT RUN` asla `PASS` sayılmaz)

## Görev şablonu

```markdown
### TASK-NNN — Başlık
- **Öncelik:** Yüksek | Orta | Düşük
- **Durum:**
- **Amaç ve kapsam:**
- **Kabul kriterleri:**
- **Bağımlılıklar:**
- **İlgili dosyalar:**
- **Doğrulama sonucu:**
- **Yayın durumu:**
```

---

## Aktif / son görevler

### TASK-015 — P2.C: Güvenli cihaz sahipliği ve kurtarma

- **Öncelik:** Yüksek
- **Durum:** Kodlandı ve test edildi — macOS, yerel Supabase (CI) ve Windows CI (2026-12-28). 2026-12-29'da kullanıcı onayıyla `main`'e fast-forward ile birleştirildi. Bulut eşleştirme varsayılan ve üretimde **kapalı kalır** (kalan engeller aşağıda). Barındırılan proje ve Lenovo NOT RUN.
- **Amaç ve kapsam:** TASK-014'teki üretim engelini (yanlış aile sahiplenmesi) çözmek ve kurtarma yolu eklemek. [Tehdit modeli](security/ownership-threat-model.md), [ADR-0020](decisions/0020-cihaz-sahipligi-ve-kurtarma.md). Kapsam dışı: barındırılan proje, Lenovo, otomatik kısıtlama, sunucudan politika uygulama.
- **Kabul kriterleri:**
  - [x] Kod / QR, hesap, yönetici izni veya onay dosyası tek başına sahiplik vermez; üçü birlikte gerekir.
  - [x] Yönetici veya belirsiz Windows hesabında eşleştirme ağa çıkmadan reddedilir.
  - [x] Onay, kod ve iptal edilen anahtar yeniden kullanılamaz; beş yanlış denemede istek kapanır.
  - [x] Kurtarma devretmez; başarısız başvuru sahipliği değiştirmez; veri aileler arasında taşınmaz; adımlar denetim kaydında.
  - [x] Kesinti, kurtarma ve iptal yerel kuralları ve kullanım verisini değiştirmez.
  - [x] Çocuk ekranında teknik kod yok; yanlış hesap uyarısı ve sonuçlar Türkçe.
  - [x] **Karar 1 (2026-12-29):** bulut eşleştirme standart günlük hesap ister; yönetici / belirsiz hesapta ret, uyarıyla geçiş yok — ADR-0020. Yöneticinin kurcalama riski açık kalır.
  - [x] **Karar 2 (2026-12-29):** sahibin iptali ve kurtarma anahtarı açık; destek incelemesi varsayılan kapalı, otomatik devir yok — ADR-0020.
  - [ ] Destek incelemesi: personel, rol, kimlik kanıtı ve prosedür — sonra kararlaştırılacak.
  - [ ] Barındırılan Supabase, Lenovo, ekranların Windows görünümü — NOT RUN.
- **Bağımlılıklar:** TASK-014.
- **Doğrulama sonucu:**
  - **macOS:** `cargo fmt`; `cargo test --workspace` 344 PASS (son hâl). Masaüstü Rust 29 PASS, Vitest 173 PASS, biçim, lint, tür denetimi. Clippy son düzeltmeden önce çalıştı; clippy'nin son hâli ve ön yüz derlemesi Windows CI'da PASS. Tarayıcı demosu: yatay taşma 1024 ve 640 px'te ölçüldü, yok; ekran görüntüsüyle yalnız 1024 px'te bakıldı.
  - **CI, dal `wp-p2c`** (FAIL'ler kayıttan silinmez; iki FAIL de test düzeneğindeydi, ürün kodu değişmedi):

    | Commit | `cloud-p2b` | `windows-p2b` |
    |---|---|---|
    | `63489c2` | [52340345569](https://github.com/mehmetakarim/Kindora/actions/runs/52340345569) FAIL — yeni pgTAP dosyasında yardımcı işlevin yetkisi eksikti | [52340345606](https://github.com/mehmetakarim/Kindora/actions/runs/52340345606) FAIL — standart kullanıcı komutunun `cmd` tırnakları |
    | `a07f66b` | [52340851065](https://github.com/mehmetakarim/Kindora/actions/runs/52340851065) PASS | iptal edildi (yerine yenisi) |
    | `8e586f3` | [52342971555](https://github.com/mehmetakarim/Kindora/actions/runs/52342971555) **PASS** | [52342971362](https://github.com/mehmetakarim/Kindora/actions/runs/52342971362) **PASS** |

  - **`cloud-p2b` (gerçek yerel Supabase, sentetik hesaplar):** pgTAP 175 / 175; uçtan uca 10 / 10; panelin veri katmanı 1 / 1; gerçek agent + helper 1 / 1; sunucu kaydında sır yok.
  - **`windows-p2b` (gerçek LocalService agent'ı, CNG yazılım anahtarı; geri döngü test sunucusu):** B-01…B-12 PASS. Yeni: B-10 yönetici hesabı ağa çıkmadan reddedildi · B-11 cihaz onayı için ebeveyn anahtarı **ve** güvenilir dosya gerekir, tek başına eşleştirmez · B-12 kurtarma devretmez, ret bir şeyi değiştirmez. B-04 ve B-07 geçici, gerçek bir **standart** Windows hesabından çalıştı.
  - **Regresyon, `8e586f3` — ilk denemede 21 / 21 PASS:** [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/52343007300) · [lenovo-l0](https://github.com/mehmetakarim/Kindora/actions/runs/52343013352) · [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/52343018754) · [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/52343023704) · [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/52343028714) · [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/52343034110) · [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/52343039624) · [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/52343048128) · [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/52343054166) · [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/52343059625) · [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/52343067260) · [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/52343072514) · [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/52343078309) · [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/52343083756) · [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/52343088920) · [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/52343094317) · [p1e6b2](https://github.com/mehmetakarim/Kindora/actions/runs/52343102718) · [p1e6b2-package](https://github.com/mehmetakarim/Kindora/actions/runs/52343099105) · [p1e7](https://github.com/mehmetakarim/Kindora/actions/runs/52343106994) · [p1f](https://github.com/mehmetakarim/Kindora/actions/runs/52343111217) · [p2a](https://github.com/mehmetakarim/Kindora/actions/runs/52343115972). 60 dakikalık dayanıklılık NOT RUN.
  - **OBS-017** yinelenmedi (tek koşu); açık risk olarak kalır.
  - **NOT RUN:** barındırılan Supabase; gerçek sunucuya HTTPS; TPM anahtarı; ekranların Windows görünümü; panelin onay düğmesiyle Windows'ta uçtan uca akış (CI dosyayı betikle yazdı); Lenovo.
  - **`main` birleştirmesi (2026-12-29):** fast-forward `66bd340` → `7635b69` (birleştirme commit'i, rebase, force push yok). **CI, `main` `7061f69` (`7635b69` + yalnız belge) — ilk denemede 23 / 23 PASS:** `cloud-p2b` [52499366034](https://github.com/mehmetakarim/Kindora/actions/runs/52499366034), `windows-p2b` [52499366071](https://github.com/mehmetakarim/Kindora/actions/runs/52499366071) ve 21 regresyon. OBS-017 yinelenmedi; açık kalır.
- **Kalan üretim engelleri:** barındırılan Supabase (proje, bölge, SMTP, Edge Function, HTTPS) ve saklama / hesap silme kararları (ADR-0019); destek incelemesi prosedürü; gerçek cihazda kabul (Lenovo, TPM, Windows görünümü); kurucu ve imzalama. Yönetici kurcalaması (T5) ve OBS-017 açık risktir.
- **Yayın durumu:** Yayınlanmadı; dağıtım yapılmadı.

### TASK-014 — P2.B: Supabase Auth, aile yönetimi ve güvenli cihaz eşleştirme

- **Öncelik:** Yüksek
- **Durum:** Kodlandı ve test edildi — macOS, yerel Supabase (CI) ve Windows CI (2026-12-28). `main`'e fast-forward ile birleştirildi. **Açık üretim engeli var** (yanlış aile sahiplenmesi). Barındırılan proje ve Lenovo NOT RUN.
- **Adlandırma:** "P2.B" kullanıcının görev kodudur; [yol haritasındaki](feasibility/implementation-roadmap.md) P4'ün (Supabase Auth + cihaz eşleştirme) karşılığıdır.
- **Amaç ve kapsam:** Ebeveyn hesabı, aile ve çocuk profilleri, cihaz kimliği, kod / QR ile eşleştirme ve iptal. Tasarım: [ADR-0019](decisions/0019-bulut-hesabi-aile-ve-cihaz-eslestirme.md). Kapsam dışı: uzaktan kısıtlama veya kural uygulama, Flutter, kurulum paketi, Lenovo, barındırılan proje.
- **Kabul kriterleri:**
  - [x] Çok aileli veri modeli; bütün tablolarda RLS; aileler arası yalıtım (doğrudan SQL ve API üzerinden).
  - [x] Kayıt, e-posta doğrulama, giriş / çıkış, parola sıfırlama, oturum yenileme, aile ve çocuk profili.
  - [x] Yetkisiz kullanıcı eşleştiremez; kod tek kullanımlık; süresi dolan ve iptal edilen kod reddedilir; kaba kuvvet ve yeniden oynatma koruması.
  - [x] İptal edilen cihaz işlem yapamaz; başka aileye geçiş yalnız iptalden sonra, yeni anahtarla.
  - [x] Kesinti, iptal ve ebeveyn çıkışı yerel kuralları ve kullanım verisini değiştirmez; bağlantı gelince kendiliğinden eşitlenir.
  - [x] Kayıtlarda kod, ad, kimlik, anahtar, imza veya belirteç yok.
  - [x] Örnek veri ile gerçek veri arayüzde ayrılır; `--dev-parent-policy` kapısı değişmedi.
  - [ ] **ÜRETİM ENGELİ (açık):** ilk eşleştirmede cihazın yanlış aile tarafından sahiplenilmesi — [ADR-0019](decisions/0019-bulut-hesabi-aile-ve-cihaz-eslestirme.md) "Açık üretim engeli". Kapanmadan bulut eşleştirme üretimde açılmaz. Çözüm [TASK-015](#task-015--p2c-güvenli-cihaz-sahipliği-ve-kurtarma) içinde, `main`'de (2026-12-29); yönetici hesapta kurcalama riski açık kalır.
  - [ ] Barındırılan Supabase projesi (Auth, SMTP, Edge Function dağıtımı, vekil IP başlığı) — NOT RUN.
  - [ ] Ekranların Windows'taki görünümü (%125 / %150), TPM'li gerçek donanım, Lenovo — NOT RUN.
- **Bağımlılıklar:** TASK-013, TASK-010 (dosya güven denetimleri).
- **İlgili dosyalar:** `supabase/`, `crates/device-cloud/`, `crates/windows-agent/src/cloud.rs` + `cloud/`, `crates/ipc-protocol/src/pairing.rs`, `apps/desktop/src/{cloud,pairing}/`, `src/ParentShell.vue`, `src/components/{PairingCard.vue,cloud/}`, `apps/desktop/src-tauri/src/{lib,parent}.rs`, `ci/p2b-device-pairing.ps1`, `.github/workflows/{cloud,windows}-p2b.yml`
- **Doğrulama sonucu:**
  - **macOS:** `cargo fmt`, clippy `-D warnings`; `cargo test --workspace` 334 PASS (son düzeltmeden önce; sonrasında `agent-core` 25 PASS). Masaüstü Rust 25 PASS. Ön yüz: biçim, lint, tür denetimi, Vitest 163 PASS, derleme. Tarayıcı demosu 1024 ve 640 px'te görüldü, yatay taşma yok (Windows penceresi değildir).
  - **CI, dal `wp-p2b`** (FAIL'ler kayıttan silinmez):

    | Commit | `cloud-p2b` | `windows-p2b` |
    |---|---|---|
    | `c9c237f` | [52220439051](https://github.com/mehmetakarim/Kindora/actions/runs/52220439051) FAIL — denetim Supabase'in kendi şemasını da kapsıyordu | — |
    | `2dd97a7` | [52220908105](https://github.com/mehmetakarim/Kindora/actions/runs/52220908105) FAIL — test düzeneği (`pg_temp`, TS sözdizimi) | — |
    | `2e1fffa` | [52222688246](https://github.com/mehmetakarim/Kindora/actions/runs/52222688246) FAIL — bir pgTAP verisi; Auth e-posta şablonunu yükleyemedi (başlangıç yarışı) | — |
    | `8b0f323` | [52222857729](https://github.com/mehmetakarim/Kindora/actions/runs/52222857729) FAIL — aynı nedenler | [52222857796](https://github.com/mehmetakarim/Kindora/actions/runs/52222857796) FAIL — **ürün hatası** [BUG-015](solutions.md) |
    | `e67a0b6` | [52225492549](https://github.com/mehmetakarim/Kindora/actions/runs/52225492549) FAIL — **güvenlik bulgusu:** var olan adresle yeniden kayıt hesabı açığa çıkarıyordu | [52225492553](https://github.com/mehmetakarim/Kindora/actions/runs/52225492553) FAIL — **ürün hatası:** bulut kapalıyken istek yanıtsız kalıyordu |
    | `9a17636` | [52225922365](https://github.com/mehmetakarim/Kindora/actions/runs/52225922365) PASS | iptal edildi (yerine yenisi) |
    | `90713c3` | [52227862960](https://github.com/mehmetakarim/Kindora/actions/runs/52227862960) **PASS** | [52227862908](https://github.com/mehmetakarim/Kindora/actions/runs/52227862908) **PASS** |

  - **`cloud-p2b` (gerçek yerel Supabase, sentetik hesaplar):** pgTAP 89 / 89; uçtan uca 8 / 8 (hesap akışları, API üzerinden yalıtım, tek kullanım, iptal ve aile değiştirme, sahte / bayat / yinelenen istek, kaba kuvvet, eşzamanlı kullanım); panelin veri katmanı; gerçek agent + helper; sunucu kaydında sır yok.
  - **`windows-p2b` (gerçek LocalService agent'ı, CNG yazılım anahtarı, dosya güveni; geri döngü test sunucusu):** B-01 varsayılan kapalı · B-02 güvenilmeyen / güvensiz ayar reddi · B-03 kod istenmeden ağ yok · B-04 eşleştirme, sunucu politikası uygulanmadı · B-05 çocuk tarafı yeniden eşleştiremez / kaldıramaz · B-06 kesinti + yeniden başlatma · B-07 iptal, yerel veri korunur, yeni anahtar · B-08 masaüstü kendiliğinden eşleştirmez · B-09 kayıtlar temiz, kısıtlama yok — hepsi PASS.
  - **Regresyon, `90713c3` — 21 / 21 PASS:** [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/52227892858) · [lenovo-l0](https://github.com/mehmetakarim/Kindora/actions/runs/52227896917) · [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/52227901754) · [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/52227905246) · [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/52227908716) · [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/52227912654) · [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/52227916170) · [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/52227920997) · [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/52227923878) · [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/52227926794) · [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/52227929910) · [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/52227935594) · [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/52227938836) · [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/52227942592) · [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/52227946695) · [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/52227949992) · [p1e6b2](https://github.com/mehmetakarim/Kindora/actions/runs/52227956968) · [p1e6b2-package](https://github.com/mehmetakarim/Kindora/actions/runs/52227953408) · [p1e7](https://github.com/mehmetakarim/Kindora/actions/runs/52227959758) · [p1f](https://github.com/mehmetakarim/Kindora/actions/runs/52227963072) · [p2a](https://github.com/mehmetakarim/Kindora/actions/runs/52227967386). 60 dakikalık dayanıklılık (`windows-p1e6b0a-soak`) NOT RUN.
  - **`main` birleştirmesi (2026-12-28):** fast-forward `f0534b3` → `14243b1` (birleştirme commit'i, rebase, force push yok). **CI, `main` `de1edf5` (`14243b1` + yalnız belge) — ilk denemede 21 / 23 PASS, 2 FAIL; yeniden denemede ikisi de PASS** (ilk FAIL'i silmez). `cloud-p2b` [52275598392](https://github.com/mehmetakarim/Kindora/actions/runs/52275598392) ve `windows-p2b` [52275598374](https://github.com/mehmetakarim/Kindora/actions/runs/52275598374) ilk denemede PASS.
    - `windows-p1f` [52275598090](https://github.com/mehmetakarim/Kindora/actions/runs/52275598090) FAIL: uygulama derlendi, paketleyici NSIS'i indirirken bağlantı kesildi (`os error 10054`) — altyapı.
    - `windows-p1e6a` [52275598306](https://github.com/mehmetakarim/Kindora/actions/runs/52275598306) FAIL: iki pencereli testte bir pencere 1 sn'de yanıt vermedi — [OBS-017](solutions.md), kök neden belirlenmedi.
  - **NOT RUN:** barındırılan Supabase; gerçek sunucuya HTTPS; TPM anahtarı; ekranların Windows görünümü; Lenovo. Önceki görevlerin NOT RUN maddeleri değişmedi.
- **Yayın durumu:** Yayınlanmadı. Dağıtım, prerelease veya barındırılan projede işlem yapılmadı.

### TASK-013 — P2.A: Yerel ebeveyn yönetim paneli

- **Öncelik:** Yüksek
- **Durum:** Kodlandı ve test edildi — macOS ve Windows CI (2026-12-25). `wp-p2a` aynı gün kullanıcı onayıyla `main`'e fast-forward ile birleştirildi (`58fd578`). Yazma kapısı varsayılan kapalı; üretimde panel salt okunur. Lenovo'da çalıştırılmadı (NOT RUN); gerçek cihaz kabulü yok.
- **Adlandırma:** "P2.A" kullanıcının görev kodudur. [Yol haritasındaki](feasibility/implementation-roadmap.md) P2 (Rust servis + helper) ile ilgisi yoktur; içerik olarak yol haritasındaki P6'nın (ebeveyn Tauri/Vue arayüzü) yerel, bulutsuz ön dilimidir.
- **Amaç ve kapsam:**
  - Ebeveynin süre kurallarını görüp düzenleyebildiği tek sayfalık Türkçe panel; kaydetmeden önce agent'ın değerlendirmesiyle önizleme.
  - Yetkili, denetlenebilir, atomik politika yazma yolu — **varsayılan kapalı bir DEV kapısının arkasında**. Tasarım: [ADR-0018](decisions/0018-yerel-ebeveyn-politika-yonetimi.md).
  - **Güvenilir ebeveyn kimlik doğrulaması yoktur.** Yazma, agent klasörüne yönetici yazma iznine dayanır; bu ebeveyn kimliği değildir ve üretimde açılmaz. Kapı kapalıyken panel salt okunurdur.
  - Kapsam dışı: Supabase, Flutter, otomatik kısıtlama, `TOPMOST`, girdi engelleme, Windows oturum kilidi, DEV kısıtlama davranışı, Lenovo.
- **Kabul kriterleri:**
  - [x] Ekranlar tek sayfada: genel bakış, günlük limit (hafta içi / hafta sonu), izinli saatler, haftalık çizelge, mola, önizleme, özet ve değişiklik geçmişi.
  - [x] Kurallar düzenlenir, kaydedilir ve sonra yeniden değiştirilir (sürüm + 1, aynı politika kimliği).
  - [x] DEV politika dosyası ebeveyn yönetiminin veri kaynağı değildir; yönetilen politika ayrı depodadır.
  - [x] Çocuk arayüzü salt okunur kalır; köprüsü politika komutu göndermez.
  - [x] Yönetici olmayan süreç politikayı değiştiremez (Windows CI: gerçek standart kullanıcı yazamadı; yönetici olmayanın yazabildiği dosya reddedildi).
  - [x] Doğrulama ve atomik uygulama; geçersiz politikada, çakışmada ve kayıt başarısızlığında önceki politika sürer.
  - [x] Her istek (uygulanan ve reddedilen) denetim kaydına yazılır.
  - [x] Önizleme P1.F değerlendirmesidir; arayüzde ikinci politika motoru yok.
  - [x] Veri modeli: politika kimliği, sürüm, cihaz / çocuk ilişkisi alanları, kurallar, son güncelleme, yetkili değişiklik kaydı.
  - [x] Kullanım veritabanı şeması ve verisi değişmedi; geçiş yok.
  - [x] Kısıtlama uygulanmaz; politika sonucu yalnız hesaplanır.
  - [ ] Panelin "Kaydet" düğmesiyle Windows'ta uçtan uca kayıt — NOT RUN (düğmenin yazdığı dosya biçimi ve agent tarafı ayrı ayrı sınandı).
  - [ ] Panelin Windows'taki görünümü (%125 / %150) — NOT RUN.
  - [ ] Gerçek cihaz (Lenovo) — NOT RUN.
  - [ ] Güvenilir ebeveyn kimlik doğrulaması — bu görevin dışında (ayrı uygulama kapısı).
- **Bağımlılıklar:** TASK-012 (P1.F politika modeli ve değerlendirme), TASK-010 (E.4 dosya güven denetimleri).
- **İlgili dosyalar:**
  - `crates/policy-admin/` (yeni), `crates/ipc-protocol/src/policy_admin.rs` (yeni), `crates/ipc-protocol/src/message.rs`
  - `crates/windows-agent/src/{policy_admin,screen_time,restriction,service,main}.rs`, `crates/agent-core/src/{lib,handler}.rs`
  - `crates/restriction-control/src/{file,windows}.rs` (`load_bytes`: aynı güven denetimleri, adı verilen dosya için)
  - `crates/screen-time/src/{policy,engine}.rs` (`from_rules` / `to_rules` / `week_preview`, `preview_input`)
  - `crates/windows-session/src/{lib,main}.rs` (`policy`, `policy-preview`)
  - `apps/desktop/src-tauri/src/{parent,lib}.rs`, `build.rs`, `capabilities/main.json`
  - `apps/desktop/src/ParentApp.vue`, `src/parent/*`, `src/components/parent/*`, `src/i18n/trParent.ts`, `src/appMode.ts`, `src/main.ts`
  - `apps/desktop/src/__tests__/parent.spec.ts`, `crates/policy-admin/tests/manager.rs`, `crates/windows-agent/tests/parent_policy.rs`
  - `ci/p2a-parent-policy.ps1`, `.github/workflows/windows-p2a.yml`
- **Doğrulama sonucu:**
  - **macOS (istek dosyası kaynağı ve saat benzetimli; Windows kabulü değildir):**
    - Rust çalışma alanı: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace` PASS — 317 test.
    - Yeni Rust testleri: istek → depo senaryoları (9: ilk kayıt, geçersiz politika, eşzamanlı düzenleme, tekrar, yazma başarısızlığı, yeniden başlatma, bozuk / yeni şemalı / elle bozulmuş depo, güvenilmeyen dosya ve kayıt sınırı, katı ayrıştırma), agent çalışma zamanı (6: varsayılan kapalı, uygulama + yeniden başlatma, retler, önizleme, DEV dosyasına öncelik, kullanılamayan depo), IPC (2: en büyük iletiler 4 KiB içinde, yazma komutu yok), kural belgesi dönüşümü (1).
    - Windows hedefiyle `cargo check`: `restriction-control`, `ipc-protocol`, `agent-core` PASS (SQLite'a bağlı crate'ler bu makinede Windows için derlenemiyor; CI derler).
    - Masaüstü Rust: fmt, clippy, test PASS — 25 test (4 yeni: kip, istek dosyası yazımı, yazılamayan klasör, eksik helper).
    - Ön yüz `npm run check` PASS — Vitest 142 test / 7 dosya (27 yeni).
    - Tarayıcıda demo veriyle panel 1024 px ve 720 px genişlikte görüldü; yatay taşma yok. Windows penceresi değildir.
  - **Windows CI, dal `wp-p2a`:**

    | Commit | `windows-p2a` | Not |
    |---|---|---|
    | `0b35272` (kod) | [51799835833](https://github.com/mehmetakarim/Kindora/actions/runs/51799835833) **FAIL** | Rust, ön yüz ve derleme adımları PASS; uçtan uca A-01…A-08 PASS, A-09'da **test betiği kusuru**: PowerShell `-match` büyük/küçük harfe duyarsız olduğundan sızıntı denetimi `verdict=OUTSIDE_ALLOWED_HOURS` satırını kural alanı saydı |
    | `3f4939f` (yalnız betik + belge) | [51802656812](https://github.com/mehmetakarim/Kindora/actions/runs/51802656812) **PASS** | A-01…A-10 PASS |

    Ürün kodu `0b35272`'den sonra değişmedi. FAIL kayıttan silinmez.
  - **`windows-p2a` uçtan uca senaryoları (`3f4939f`; gerçek LocalService agent'ı, gerçek sahip + DACL denetimi, gerçek helper komutları; sentetik, yükseltilmiş runner):**

    | # | Senaryo | Sonuç |
    |---|---|---|
    | A-01 | Varsayılan: kapı `DISABLED`; agent klasörüne konan istek yok sayıldı; politika deposu oluşturulmadı | PASS |
    | A-02 | `--dev-parent-policy`: kapı `DEV_ADMIN_FILE`; depo LocalService veri klasöründe, Users erişimi yok | PASS |
    | A-03 | Panelin yazdığı biçimde (klasör içinde geçici dosya + yeniden adlandırma, devralınan ACL, sahip `BUILTIN\Administrators`) istek uygulandı: sürüm 1, motor `PARENT_LOCAL` | PASS |
    | A-04 | Aynı dosya `BUILTIN\Users` için yazılabilir yapılınca `REJECTED_UNTRUSTED` (`file_insecure`); içerik okunmadı; aynı hata yinelenmedi | PASS |
    | A-05 | Gerçek standart kullanıcı (geçici yerel hesap) agent klasörüne yazamadı | PASS |
    | A-06 | Çakışan aralık ve sınır dışı mola → `REJECTED_INVALID`; eski sürüm → `REJECTED_CONFLICT`; aynı istek kimliği yeniden uygulanmadı; geçerli istek sürüm 2 | PASS |
    | A-07 | `policy-preview`: geçerli taslak değerlendirildi, geçersiz taslak hata kodu döndü; sürüm, geçmiş ve olay sayısı değişmedi | PASS |
    | A-08 | Agent yeniden başlatıldı: sürüm, politika kimliği ve 5 geçmiş kaydı korundu | PASS |
    | A-09 | Masaüstü yalnız `--parent` ile ebeveyn kipinde açıldı ("Kindora — Ebeveyn paneli"); paneli açmak istek yazmadı; kayıtta kural yok | PASS |
    | A-10 | Kapı kapatılınca yönetilen politika kullanılmadı, depoya dokunulmadı (karma aynı); kullanım veritabanı şema v2, bütünlük tamam; kısıtlama hiç uygulanmadı | PASS |

  - **Regresyon, `wp-p2a` `0b35272` — 20 / 20 PASS:** [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51799864643) · [lenovo-l0](https://github.com/mehmetakarim/Kindora/actions/runs/51799869297) · [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51799874453) · [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51799879369) · [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51799884695) · [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/51799889506) · [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51799895042) · [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51799899615) · [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51799903970) · [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51799907631) · [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51799912062) · [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51799917564) · [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51799923253) · [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51799928466) · [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51799933832) · [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51799938517) · [p1e6b2](https://github.com/mehmetakarim/Kindora/actions/runs/51799943297) · [p1e6b2-package](https://github.com/mehmetakarim/Kindora/actions/runs/51799948570) · [p1e7](https://github.com/mehmetakarim/Kindora/actions/runs/51799954345) · [p1f](https://github.com/mehmetakarim/Kindora/actions/runs/51799959413)
  - **`main` birleştirmesi (2026-12-25):** fast-forward `f534c1f` → `58fd578` (birleştirme commit'i yok, force push / rebase yok). **Windows CI, `main` `58fd578` — 21 / 21 PASS**; `windows-p2a` [51810296906](https://github.com/mehmetakarim/Kindora/actions/runs/51810296906), `windows-p1f` [51810297032](https://github.com/mehmetakarim/Kindora/actions/runs/51810297032), diğerleri aynı commit'in çalıştırmalarında. Lenovo kurulumu ve manuel test yapılmadı.
  - **NOT RUN:**
    - Panelin "Kaydet" düğmesinin Windows'ta tıklanarak uçtan uca kaydı; yükseltilmemiş panelin gerçek bir yönetici hesabında `write_denied` alması.
    - Panelin Windows'taki görünümü; Lenovo.
    - İstemci Windows sürümlerinde yükseltilmiş sürecin oluşturduğu dosyanın sahibi (CI'da Windows Server: `BUILTIN\Administrators`). Sahip kullanıcı hesabı olursa agent isteği güvenilmez sayıp **reddeder** (kapalı yönde).
    - Yeni `PolicySource` değeriyle eski helper / masaüstü ikilisinin birlikte çalışması.
- **Yayın durumu:** Yok (paket veya prerelease üretilmedi).

### TASK-012 — P1.F: Yerel süre politikaları (politika motoru ve tek durum kartı)

- **Öncelik:** Yüksek
- **Durum:** Kodlandı ve test edildi — macOS ve Windows CI (2026-12-25). `wp-f` aynı gün kullanıcı onayıyla `main`'e fast-forward ile birleştirildi (`77f95fd`). Lenovo'da çalıştırılmadı (NOT RUN); gerçek cihaz kabulü yok.
- **Amaç ve kapsam:**
  - Agent'ta merkezi, çevrimdışı politika değerlendirmesi: günlük limit, hafta içi / hafta sonu limitleri, izinli saatler, isteğe bağlı günlük çizelge, mola. Tasarım: [ADR-0017](decisions/0017-yerel-sure-politikasi-motoru.md).
  - Politika sonucu **yalnız hesaplanır ve gösterilir**; kısıtlama otomatik uygulanmaz. DEV kısıtlama davranışı değişmedi.
  - Masaüstünde aynı bilgiyi gösteren kartlar tek kartta birleştirildi.
  - Kapsam dışı: Supabase / ebeveyn uygulaması, `TOPMOST`, girdi engelleme, Windows oturum kilidi, yeni SQLite geçişi, Lenovo testi.
- **Kabul kriterleri:**
  - [x] Günlük limit; hafta içi ve hafta sonu için ayrı limit; izinli saatler; isteğe bağlı günlük çizelge; mola aralığı, süresi ve geri sayımı.
  - [x] Yalnız `ACTIVE` süre limiti tüketir; `IDLE` / kilit / uyku / `UNKNOWN` tüketmez.
  - [x] Gün değişimi, saat dilimi, yaz saati ve yeniden başlatma kuralları tanımlı (ADR-0017 §4) ve testli.
  - [x] Yeniden başlatma günlük limiti sıfırlamaz (saat 1 gün geri alınıp yeniden başlatılsa da).
  - [x] Mola bitince kullanılabilir süre yeniden hesaplanır.
  - [x] Bozuk politika veya veritabanında güvenli davranış: son geçerli politika / eksik sayım yönü, sonuç `degraded` ile işaretli, kısıtlama önerisi yok.
  - [x] SQLite şeması değişmedi; mevcut kullanım verisi korunur; eski veritabanı ve IPC uyumlu.
  - [x] Varsayılan yapılandırmada otomatik kısıtlama kapalı; kısıtlama motoru açıkken de politika sonucu kısıtlama üretmez (Windows CI'da ölçüldü).
  - [x] Masaüstü: bugünkü kullanım, kalan hak, sıradaki mola, etkin mola, kullanımın izinli olup olmadığı — tek kartta, tek kaynaktan; değiştirme denetimi yok.
  - [ ] Kartın Windows'taki görünümü (metin, yerleşim, %125 / %150) — NOT RUN.
  - [ ] Gerçek cihaz (Lenovo) — NOT RUN.
  - [x] `main` birleştirmesi (2026-12-25).
  - [ ] Gerçek cihazda kullanıcı kabulü.
- **Bağımlılıklar:** TASK-008 (P1.C ölçüm ve politika temeli), TASK-010 (E.5B `GET_RESTRICTION`, E.7 durum kartı).
- **İlgili dosyalar:**
  - `crates/screen-time/src/{schedule,evaluate,policy,engine,day,store}.rs`, `crates/screen-time/tests/policy_engine.rs`
  - `crates/ipc-protocol/src/{message,bridge}.rs` (`PolicyEvaluation`), `crates/windows-agent/src/screen_time.rs`
  - `apps/desktop/src-tauri/src/{view,supervisor}.rs`
  - `apps/desktop/src/agent/{types,validate,presentation,demoSource}.ts`, `apps/desktop/src/i18n/tr.ts`
  - `apps/desktop/src/components/{KindoraStatusCard,MeasurementCard}.vue`, `apps/desktop/src/App.vue`; `TodayCard.vue` ve `BreakCard.vue` kaldırıldı
  - `apps/desktop/src/__tests__/{policy,restriction,screenTime}.spec.ts`
  - `ci/p1f-local-policy.ps1`, `.github/workflows/windows-p1f.yml`
- **Doğrulama sonucu:**
  - **macOS (benzetilmiş saat; Windows kabulü değildir):**
    - Rust çalışma alanı: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace` PASS — 299 test.
    - Yeni Rust testleri: çizelge ve saat ayrıştırma (4), DEV dosyası ve kanonik kayıt (5), değerlendirme sınırları (11; 9 800 girdilik tutarlılık taraması dahil), başlangıç günü (1), motor + SQLite senaryoları (12), IPC uyumluluğu ve doğrulama (2), en büyük yanıtın köprü satırı sınırına sığması.
    - Masaüstü Rust: fmt, clippy, test PASS — 21 test (2 yeni).
    - Ön yüz `npm run check` (Prettier, ESLint, vue-tsc, Vitest, derleme) PASS — Vitest 115 test / 6 dosya (21 yeni).
    - Tarayıcıda demo veriyle kart 1024 px ve 720 px genişlikte görüldü; yatay taşma yok (720 px'te `scrollWidth` 720). Windows penceresi değildir.
  - **Windows CI, dal `wp-f`:**

    | Commit | `windows-p1f` | Not |
    |---|---|---|
    | `316a232` (kod) | [51771269721](https://github.com/mehmetakarim/Kindora/actions/runs/51771269721) **FAIL** | Rust, ön yüz ve derleme adımları PASS; uçtan uca betik P-01'de durdu — **test betiği kusuru**: `Wait-Status` parametresi `Wait-Until`'in `$cond` parametresini gölgeledi (PowerShell dinamik kapsam), betik kendini çağırdı |
    | `6083d24` (yalnız betik + belge) | [51774454580](https://github.com/mehmetakarim/Kindora/actions/runs/51774454580) **FAIL** | P-01'de **test varsayımı**: kullanım deposu açtığı şemayı bildirir (aynı başlatmada kısıtlama adımı v2'ye geçmeden önce v1) |
    | `b8f633e` (yalnız betik) | [51776830962](https://github.com/mehmetakarim/Kindora/actions/runs/51776830962) **PASS** | P-01…P-10 PASS |

    Ürün kodu `316a232`'den sonra değişmedi. İki FAIL kayıttan silinmez.
  - **`windows-p1f` uçtan uca senaryoları (`b8f633e`; gerçek LocalService agent'ı, gerçek arka plan helper'ı — DEV kısıtlama ekranı etkin —, gerçek Tauri penceresi; sentetik runner, benzetilmiş girdi):**

    | # | Senaryo | Sonuç |
    |---|---|---|
    | P-01 | Politika dosyası yok: sonuç `ALLOWED`, `DISPLAY_ONLY` | PASS |
    | P-02 | P1.C biçimli dosya değişmeden kabul edilir | PASS |
    | P-03 | İzinli saat dışı: `OUTSIDE_ALLOWED_HOURS`; agent `FREE`, `RESTRICTION_APPLIED` yok, kısıtlama penceresi açılmadı (10 sn izlendi) | PASS |
    | P-04 | İzinli saat içi: `ALLOWED`, aralığın bitişine kalan süre | PASS |
    | P-05 | Çizelgeden gelen 60 sn'lik gün limiti ölçülen kullanımla doldu: `DAILY_LIMIT_REACHED`; kısıtlama yok | PASS |
    | P-06 | Servis iki kez yeniden başlatıldı: ilk yanıt yine `DAILY_LIMIT_REACHED`; agent hiç `ALLOWED` hesaplamadı; `LIMIT_REACHED` olayı bir kez | PASS |
    | P-07 | Mola: `BREAK_TIME` → `ALLOWED`; kullanılabilir süre sonraki molayla sınırlı (60 sn) | PASS |
    | P-08 | Çakışan aralıklar → `INVALID_KEPT_LAST` + `POLICY_FALLBACK`; eski sürüm → `VERSION_REJECTED` | PASS |
    | P-09 | Dosya kaldırıldı: varsayılanlar, bugünkü kullanım korundu, şema v2, karantina yok | PASS |
    | P-10 | Masaüstü dört sonucu da gösterdi; kayıtta yalnız sonuç adı; temiz kapanış | PASS |

    Bütün çalıştırma boyunca kısıtlama motoru hiçbir şey uygulamadı ve kısıtlama penceresi hiç gösterilmedi.
  - **Regresyon, `wp-f` `316a232` — 19 / 19 PASS:** [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51771300594) · [lenovo-l0](https://github.com/mehmetakarim/Kindora/actions/runs/51771304044) · [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51771307238) · [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51771310643) · [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51771313929) · [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/51771317265) · [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51771320636) · [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51771323906) · [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51771327165) · [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51771330310) · [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51771333390) · [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51771336781) · [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51771339755) · [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51771343061) · [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51771346462) · [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51771349764) · [p1e6b2](https://github.com/mehmetakarim/Kindora/actions/runs/51771353415) · [p1e6b2-package](https://github.com/mehmetakarim/Kindora/actions/runs/51771357034) · [p1e7](https://github.com/mehmetakarim/Kindora/actions/runs/51771360582)
  - **`main` birleştirmesi (2026-12-25, kullanıcı onayıyla):** `wp-f` `main`'e **fast-forward** ile alındı (`17ab0fc` → `77f95fd`; birleştirme commit'i yok, force push yok). Yeni geçiş, Lenovo kurulumu ve yeni manuel test **yapılmadı**.
  - **Windows CI, `main` `77f95fd` — 19 PASS, 1 FAIL:**
    - PASS: [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51786426217) · [lenovo-l0](https://github.com/mehmetakarim/Kindora/actions/runs/51786426303) · [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51786426286) · [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51786426355) · [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51786426221) · [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/51786426366) · [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51786426203) · [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51786426256) · [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51786426315) · [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51786426293) · [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51786426154) · [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51786426263) · [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51786426246) · [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51786426306) · [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51786426292) · [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51786426275) · [p1e6b2-package](https://github.com/mehmetakarim/Kindora/actions/runs/51786426353) · [p1e7](https://github.com/mehmetakarim/Kindora/actions/runs/51786426290) · [p1f](https://github.com/mehmetakarim/Kindora/actions/runs/51786426240)
    - **FAIL:** `windows-p1e6b2` [51786426310](https://github.com/mehmetakarim/Kindora/actions/runs/51786426310) — Rust test adımında `agent_thread_publishes_disabled_free_restricted_and_free_again`: kısıtlama vaktinde kalktı, ama etiket `expired` yerine `hard_deadline` idi (kayıt: `reason=hard_deadline consumed_ms=2999`, istenen 3000 ms). Bu kayıtlı [OBS-015](solutions.md)'tir; P1.F kodu kısıtlama motoruna dokunmaz. Aynı test `wp-f` `316a232`'de PASS idi. Beklenti iki CI betiğinde daraltılmıştı, bu Rust testinde kalmıştı; test aynı kuralla düzeltildi (yalnız test, ürün kodu değişmedi). Sonraki commit'in sonucu aşağıda; bu FAIL kayıttan silinmez.
  - **Windows CI, `main` `d08b142` (test düzeltmesi + belge) — 20 / 20 PASS:** `windows-p1f` [51789623441](https://github.com/mehmetakarim/Kindora/actions/runs/51789623441), `windows-p1e6b2` [51789623515](https://github.com/mehmetakarim/Kindora/actions/runs/51789623515); diğerleri aynı commit'in çalıştırmalarında. `77f95fd`'deki başarısız çalıştırmanın yeniden denemesi de PASS (2. deneme) — ilk FAIL'i silmez.
  - **NOT RUN:**
    - Windows'ta hafta içi / hafta sonu geçişi, gece yarısı, saat dilimi ve yaz saati değişikliği (yalnız benzetilmiş saatli birim testleri).
    - Kartın Windows'taki görünümü; Lenovo; standart kullanıcı hesabı.
    - Eski ikili (P1.E.7 ve öncesi) ile yeni agent'ın birlikte çalıştırılması (tel biçimi uyumluluğu birim testiyle sınandı).
    - Çizelgeli bir kayıttan sonra eski agent ikilisine geri dönüş (tasarım: kayıt yok sayılır; çalıştırılmadı).
- **Yayın durumu:** Yok (paket veya prerelease üretilmedi; `wp-f`'de çalışan `windows-p1e6b2-package` yalnız regresyon denetimidir).

### TASK-011 — BUG-012 düzeltmesi: kullanım süresi köprüsü başlangıç yarışı ve test süreç temizliği

- **Öncelik:** Yüksek
- **Durum:** Tamamlandı — macOS ve Windows CI PASS (2026-12-08). Gerçek cihazda ayrıca denenmedi (NOT RUN).
- **Amaç ve kapsam:**
  - Helper'ın `UNAVAILABLE` yanıtını kalıcı "desteklenmiyor" saymasını düzeltmek.
  - Başarısız testlerin alt süreç bırakıp CI'ı askıda bırakmasını önlemek.
  - Agent çalışma davranışı ve IPC sözleşmesi değişmez. Agent'a yalnız konsol modunda bir test kapısı eklendi.
- **Kabul kriterleri:**
  - [x] BUG-012 deterministik olarak yeniden üretildi (macOS: düzeltilmemiş helper 3/3 FAIL).
  - [x] Ürün davranışı düzeltildi (yanıt sınıflandırması + sınırlı yeniden deneme).
  - [x] Test süreç temizliği doğrulandı (`Drop` + panik sonrası süreç kalmadığı testi).
  - [x] Windows'ta yeniden üretim (yayımlanmış P1.D helper) ve düzeltme.
  - [x] P1.A–P1.D, P1.E.1, P1.E.2/E.3 regresyonu PASS.
- **Bağımlılıklar:** TASK-008 (hatanın kaynağı), TASK-010 (bulunduğu yer).
- **İlgili dosyalar:**
  - `crates/windows-session/src/lib.rs`, `crates/windows-session/tests/screen_time_client.rs`
  - `crates/windows-agent/src/{main,screen_time}.rs` (test kapısı)
  - `crates/windows-agent/tests/{screen_time_e2e,bridge_lifecycle}.rs`
  - `ci/bug012-bridge-race.ps1`, `.github/workflows/windows-bug012.yml`
  - Kayıt: [BUG-012](solutions.md)
- **Doğrulama sonucu:**
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` (+ Windows hedefi), `cargo test --workspace` PASS. `screen_time_e2e` 9/9 tekrar PASS; test sonrası Kindora süreci kalmadı.
  - **Windows CI (`b0f1b71`, doğrulama dalı `wp-a-bug012`) — yedi iş akışının hepsi PASS:** [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/47933835819), [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/47933835811), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/47933843877), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/47933850713), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/47933856945), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/47933863388), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/47933871361).
    - **Yeniden üretim (yayımlanmış `p1d-windows-test.1` helper'ı):** motor kapalıyken 3 anlık görüntü; motor başladıktan sonraki 20 sn'de 9 anlık görüntü, **0**'ında kullanım süresi; bağlantı sayısı 1.
    - **Düzeltme:** 5/5 turda aynı bağlantıda kullanım süresi; motor başladıktan sonra 4005–4016 ms.
    - **Tekrar:** `screen_time_e2e` dosyası 5 tekrar PASS (45–48 sn); takılma yok.
    - **İlk CI turunda bulunan test kusuru:** dosyadaki testler Windows'ta tek adlandırılmış boruyu paylaşıp çakıştı. Hızlıca başarısız oldu, askıda kalmadı; testler sıraya sokuldu.
  - **OBS-013 — yeniden üretim adımının sağlamlaştırılması (2026-12-08, yalnız CI betiği; ürün kodu değişmedi):** `ci/bug012-bridge-race.ps1` artık her denemeyi bağlantı kanıtıyla sınıflandırır (yeniden bağlanan eski helper = geçersiz ölçüm, sınırlı yineleme; sınır aşılırsa INCONCLUSIVE, PASS değil). Kayıt ve kanıtlar: [OBS-013](solutions.md). Sağlamlaştırılmış betikle 9 çalıştırma, 9 PASS (yeniden çalıştırma yok): yalnız betik değişikliğiyle 7 ([48024736747](https://github.com/mehmetakarim/Kindora/actions/runs/48024736747), [48024742730](https://github.com/mehmetakarim/Kindora/actions/runs/48024742730), [48026857235](https://github.com/mehmetakarim/Kindora/actions/runs/48026857235), [48028008663](https://github.com/mehmetakarim/Kindora/actions/runs/48028008663), [48029169161](https://github.com/mehmetakarim/Kindora/actions/runs/48029169161), [48030334164](https://github.com/mehmetakarim/Kindora/actions/runs/48030334164), [48031494293](https://github.com/mehmetakarim/Kindora/actions/runs/48031494293)), P1.E.5B koduyla 2 ([48024803398](https://github.com/mehmetakarim/Kindora/actions/runs/48024803398), `main` [48028682706](https://github.com/mehmetakarim/Kindora/actions/runs/48028682706)). Bu iş akışının tekrarları test betiğinin kararlılığını ölçer; ürün kodu doğrulaması değildir.
  - **NOT RUN:** Lenovo'da doğrulama; CI adımının askıda kalma mekanizmasının (yetim süreç + `tee`) ayrıca kanıtı.
- **Yayın durumu:** Yok (yeni prerelease oluşturulmadı).

### TASK-010 — P1.E: Yerel Kindora kullanım kısıtlaması PoC'si (ölçüm odaklı)

- **Öncelik:** Yüksek
- **Durum:** Devam ediyor.
  - **E.7 masaüstünde salt okunur kısıtlama durumu kodlandı ve test edildi** (2026-12-25; `wp-e7` aynı gün `main`'e fast-forward ile birleştirildi, `ed1b2f5`). E.6B.1 / E.6B.2 nihai kabulü açık (Lenovo operatör bildirimi: [plan §2A–§2B](plans/p1e6b1-lenovo-kabul.md)).
  - Kapsam kararları K-1…K-10 verildi (2026-10-31).
  - E.0 belgeleri ve E.1 düzeltmesi tamam (2026-10-31).
  - ADR-0016 mimari yönü kabul edildi; **E.2 saf durum makinesi tamam** (2026-12-07).
  - **E.3 SQLite v2 kalıcılık adaptörü tamam** (2026-12-07): macOS ve Windows CI regresyonunun tamamı PASS.
  - **E.4 DEV denetim dosyası ayrıştırması ve Windows dosya/ACL güveni kodlandı ve test edildi** (2026-12-08): macOS ve Windows CI sonuçları aşağıda.
  - **E.5A agent entegrasyonu ve güvenli kalıcılık kodlandı ve test edildi** (2026-12-08): tekrar oynatma koruması, çalışma dönemi, yedekli v2 geçişi; sonuçlar aşağıda.
    - **E.5A CI kabulü (2026-12-08):** `936a16d` commit'ine bağlı dokuz Windows iş akışının hepsi `main` üzerinde `success` (bağlantılar aşağıda). Bu bir **geliştirme/CI kabulüdür**; gerçek Lenovo kabulü veya üretim yayını değildir (ikisi de NOT RUN / yok).
  - **E.5B salt okunur IPC kodlandı ve test edildi** (2026-12-08): `GET_RESTRICTION`, beş durumlu yanıt modeli, köprü anlık görüntüsü; macOS ve Windows CI sonuçları aşağıda. Lenovo NOT RUN.
  - **E.6A kısıtlama ekranı yaşam döngüsü ve fail-open güvenliği kodlandı ve test edildi** (2026-12-08): normal boyutlu tanılama penceresi (tam ekran değil, en üstte değil, odak almaz, kapatılabilir), yalnız `--dev-restriction-surface` ile. **Kullanım kısıtlaması değildir; tam ekran kısıtlamanın güvenli olduğunun kanıtı da değildir.** E.6B (tam ekran) başlamadı ve ayrı onay gerektirir.
    - **E.6A CI kabulü (2026-12-08):** `1f6890b` commit'ine bağlı on bir Windows iş akışının hepsi `main` üzerinde `success` (bağımsız doğrulandı; bağlantılar aşağıda). Bu bir **geliştirme/CI kabulüdür**; Lenovo kabulü ve tam ekran güvenlik doğrulaması **yapılmadı**.
  - **E.6B.0 ayrı ekran süreci ve dış gözetmen kodlandı ve test edildi** (2026-12-08): `activity` pencere oluşturmaz; `kindora-helper surface` sürecini başlatır, izler ve gerektiğinde sonlandırır. Pencere hâlâ normal boyutlu tanılama penceresidir. **Tam ekran, `TOPMOST` ve kullanımı engelleyen davranış yok;** E.6B.1+ başlamadı ve ayrı onay gerektirir.
  - **E.6B.0A sağlamlaştırma kodlandı ve test edildi** (2026-12-09): helper'ın ekran rolleri agent sunucusunun kimliğini doğrular (sahte agent ekran açamaz); `windows-p1e5a` hatasının kök nedeni kanıtlandı (test kusuru, BUG-014); birlikte donma için karar belgesi; 60 dakikalık dayanıklılık çalıştırması. Sonuçlar aşağıda **E.6B.0'dan ayrı** tutulur. **Açık gözlem:** ilk 60 dakikalık çalıştırma FAIL — dış watchdog bir ekran sürecini nedeni bilinmeden sonlandırdı ([OBS-016](solutions.md)); ikinci çalıştırma PASS. **Tam boyutlu pencere, `TOPMOST` yok; E.6B.1 başlamadı (öneri: NO-GO).**
  - **E.6B.1 tek monitörde tam boyutlu pencere kodlandı ve Windows CI'da test edildi** (2026-12-23): yalnız `--dev-surface-full-size` DEV/CI bayrağıyla; birincil monitörün çalışma alanı; `TOPMOST` değil, odak almaz, kapatılabilir; kanca / girdi engelleme / oturum kilidi yok. Güvenlik ön kapısı (birlikte donma) önce normal pencereyle, sonra tam boyutla ölçüldü. **İki ayrı kabul:** teknik CI kabulü aşağıdaki blokta; **gerçek konsol kurtarma kabulü NOT RUN** — bu olmadan E.6B.1 nihai PASS değildir. E.6B.2 / E.6B.3 başlamadı; `TOPMOST` yok; Lenovo kurulumu yok.
  - **E.6B.2 monitör başına pencere, DPI ve ekran düzeni değişiklikleri kodlandı ve Windows CI'da test edildi** (2026-12-23; 2026-12-24'te kullanıcı onayıyla `main`'e birleştirildi, test paketi `Kindora-P1E6B2-Windows-x64` hazırlandı — ayrı blok aşağıda; Lenovo kurulumu **onaylı değil**): yalnız `--dev-surface-all-monitors` DEV/CI bayrağıyla etkin her monitörün çalışma alanına ayrı pencere; düzen değişince süreç yeniden başlamadan yeniden yerleşim; süreç Per-Monitor v2 DPI farkında. `TOPMOST`, kanca, girdi engelleme, oturum kilidi, odak alma yok; eşikler değişmedi. CI'da ikinci monitör ve DPI **benzetimdir**; gerçek çoklu monitör kabulü **NOT RUN**. E.6B.1'in nihai kabul şartı değişmedi. E.6B.3 başlamadı.
  - **E.6B.0B watchdog güvenilirliği sağlamlaştırması kodlandı ve test edildi** (2026-12-09, OBS-016): UI iş parçacığından dosya sistemi çağrısı ve kilit altında kayıt yazımı çıkarıldı; UI yaşı ileti döngüsünün canlılığını ölçer; gerçek takılma ile yanlış pozitif ayrı testlerle doğrulandı; üç bağımsız 60 dakikalık çalıştırma. 3 sn'lik eşik değişmedi. **OBS-016'nın tarihsel kök nedeni kanıtlanmadı.** Sonuçlar aşağıda ayrı blokta. **E.6B.1 başlamadı.**
  - **OBS-014 kök nedeni kanıtlandı ve düzeltildi** (2026-12-08): Windows boru taşıması, okuma zaman aşımı anında gelen baytları atıyordu; düzeltme kullanıcı onayıyla ayrı commit olarak uygulandı. Ayrıntı: [docs/solutions.md](solutions.md).
  - Özellik **varsayılan kapalıdır** (yalnız `--dev-restriction` DEV/CI bayrağıyla). Açıkken bile `Restricted` yalnız agent'ın **iç durumudur**: ekran, kilit, engelleme yok; IPC'de yalnız **okuma** komutu var (uygulama/kaldırma komutu yok). Gerçek cihazda etkin değil; hiçbir gerçek veritabanı v2'ye yükseltilmedi. E.6+ ayrı onay bekliyor.
- **Amaç ve kapsam:**
  - ADR-0001 Kindora kısıtlamasının yerel, geri alınabilir ve ölçülebilir ilk sürümü.
  - Kısıtlama yalnız DEV dosyasıyla uygulanır; varsayılan 10 dk, mutlak sınır 30 dk; fail-open; geçici Win32 kısıtlama ekranı.
  - Klavye kancası, LocalSystem, Windows oturum kilidi, Supabase ve uzaktan kaldırma yok.
  - Ayrıntı: [plans/p1e-proposal.md](plans/p1e-proposal.md).
- **Kabul kriterleri:** E.0'da kesinleşti ve kullanıcı tarafından onaylandı (ön kapı 2026-10-31, mimari yönü 2026-12-07): [ADR-0016 §8](decisions/0016-yerel-kindora-kisitlamasi-poc.md). Her alt görev ayrı kullanıcı yetkilendirmesiyle başlar.
- **Alt görevler:**
  - [x] E.0 belgeleri hazırlandı: [ADR-0016](decisions/0016-yerel-kindora-kisitlamasi-poc.md) (kabul kriterleri, fail-open matrisi, kurtarma sınıflandırması, tehdit modeli, CI ve Lenovo planı). **Onaylandı:** E.0 kararları 2026-10-31, mimari yönü 2026-12-07 (E.2 yetkilendirmesi).
  - [x] **E.1 OBS-011 sağlamlaştırma** — kök neden gerçek Windows'ta doğrulandı ve düzeltildi ([BUG-011](solutions.md)).
    - Konsol kapanışı: düzeltme öncesi 3/3 UNCLEAN → sonrası 3/3 CLEAN.
    - Gerçek oturum kapatma: Lenovo'da isteğe bağlı, NOT RUN.
  - [x] **E.2 kısıtlama durum makinesi ve güvenli zaman modeli** — `crates/restriction` (saf Rust; platform, UI, SQLite, IPC yok).
    - Türler: `RestrictionState` (`Free` / `Restricted`), `RestrictionReason`, `ReleaseReason`, `RestrictionPolicy`, `RestrictionSnapshot`, `RestrictionTransition`; enjekte edilen `TimeSource`.
    - 22 test: 19 senaryo (görev listesi 1–20), 2 değişmezlik testi, 1 kayıt biçimi testi.
    - Zaman modeli ve garantilerin varsayımları: [ADR-0016 §13](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
  - [x] **E.3 SQLite v2 kalıcılığı ve güvenli geçiş** — `crates/restriction-store` (adaptör; çekirdek SQLite'tan bağımsız kaldı).
    - Zaman kararları uygulandı: varsayılan `resume_across_epoch = false`; dönem değişince `FREE` / `epoch_changed` ([ADR-0016 §14.1](decisions/0016-yerel-kindora-kisitlamasi-poc.md)).
    - v1 → v2: yalnız `restriction_state` tablosu; tek transaction; idempotent; v0 ve v3+ dosyalarına yazılmaz.
    - `load` / `save` / `clear` / `schema_version` / `migrate`; kalıcılık hatalarında güvenli yön (`PersistedMachine`).
    - 12 test, zorunlu 18 maddeyi kapsar (eşleme aşağıda).
  - [x] **E.4 DEV denetim dosyası: ayrıştırma, doğrulama ve Windows ACL güveni** — `crates/restriction-control` (agent'a bağlı değil).
    - Şema ve kurallar: [ADR-0016 §15](decisions/0016-yerel-kindora-kisitlamasi-poc.md). Alanlar: `kind`, `dev_only`, `version`, `action`, `request_id`, `duration_secs`; gizli anahtar veya parola yok.
    - Saf ayrıştırma (19 test): geçerli `apply` / `release`, varsayılan 600, 1800 sınırı, 1801 / 0 / negatif ret, bilinmeyen sürüm, bilinmeyen alan, yanlış tür, eksik alan, bozuk JSON (her uzunlukta kesilmiş dosya dahil), büyük dosya, yinelenen anahtar, taşan ve tamsayı olmayan süre, UTF-8/BOM, kararlı hata kodları.
    - Güvenlik kuralları (5 saf test): izin listesi; SID ve erişim maskesiyle karar.
    - Durum makinesiyle bütünleşme (7 test, yalnız testte): tekrarlanan dosya süreyi uzatmaz; farklı kimlik süren kısıtlamayı değiştiremez; geçersiz dosya makineye ulaşmaz; `release` → `AdminRelease`.
    - Gerçek Windows (12 test + LocalService betiği): aşağıda.
  - [x] **E.5A Agent entegrasyonu ve güvenli kalıcılık** — `crates/windows-agent/src/restriction.rs`, `crates/restriction-store`, `crates/screen-time/src/store.rs`. Tasarım: [ADR-0016 §16](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
    - Tekrar oynatma koruması: kalıcı yüksek su işareti (`request_id <= işaret` uygulanmaz); `apply` ve `release` kapsamda; işaret ve durum tek satırda atomik; kısıtlama bitince satır silinmez.
    - SQL şeması değişmedi (v2, tek ek tablo); yalnız satırın kayıt biçimi sürümü 1 → 2.
    - Çalışma dönemi: süreç başına işletim sistemi rastgele sayısı; yeniden başlayan agent kısıtlamayı sürdürmez.
    - DEV dosyası: yalnız agent klasöründen, P1.E.4 güven denetimiyle; 5 sn yoklama, sınırlı yeniden deneme, yinelenmeyen olay kaydı.
    - v1 → v2: yalnız `--dev-restriction-migrate` ile, doğrulanmış `VACUUM INTO` yedeğinden sonra.
    - Kullanım süresi deposu şema v2'yi kalıcı açar; v3+ dosyaya yazılmaz.
  - [x] **E.5B Salt okunur IPC** (`GET_RESTRICTION` + köprü anlık görüntüsü) — `crates/ipc-protocol`, `crates/agent-core`, `crates/windows-agent/src/{restriction,screen_time}.rs`, `crates/windows-session`. Tasarım: [ADR-0016 §17](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
    - Tek yeni komut, salt okunur; yazma komutu yok. Helper yetkilendirmesi, pipe güvenliği ve LocalService hesabı değişmedi.
    - Durumlar: `DISABLED` / `FREE` / `RESTRICTED` / `UNAVAILABLE` / `UNSUPPORTED` (son ikisi ve ilki birbirinden farklı anlamdadır).
    - Agent tek tutarlı anlık görüntü yayımlar (her adımda, `tick`'ten sonra); 5 sn'den eski anlık görüntü `UNAVAILABLE` olarak yanıtlanır. "Hazır değil" hata kodu değildir, bağlantı hata bütçesini tüketmez.
    - Helper yanıtı aynen aktarır; süre üretmez, önceki yanıtı saklamaz. Eski agent → `UNSUPPORTED` (yalnız o bağlantıda). Bozuk/tutarsız yanıt → `UNAVAILABLE` (bağlantı korunur) veya protokol hatası (zarf bozuksa).
    - Köprü anlık görüntüsünde isteğe bağlı `restriction` alanı; köprü isteği hâlâ yalnız `refresh`. Masaüstü arayüzü **değiştirilmedi** (gösterim E.7).
  - [x] **E.6A Kısıtlama ekranı yaşam döngüsü ve fail-open** — `crates/windows-session/src/surface/`. Tasarım: [ADR-0016 §18](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
    - `RestrictionSurface`: `Hidden` / `Visible` / `Closing` / `Unavailable`. Yalnız `kindora-helper activity --dev-restriction-surface` yönetir; köprü pencere oluşturamaz.
    - Pencere: 520×300, başlık ve kapatma düğmesi; tam ekran / en üstte / odak / kanca / girdi engelleme yok.
    - Görünürlük yalnız taze (≤ 4 sn) ve doğrulanmış `RESTRICTED` kanıtına dayanır; kalan süreyi helper üretmez.
    - IPC ayrı iş parçacığında (1 sn); UI kanıt yaşını kendisi de denetler; kilitsiz watchdog 5,5 sn'de kapatma iletisi, 7 sn'de süreç sonlandırma. Kabul sınırı 10 sn.
    - Pencerenin kapanması (kullanıcı dahil) agent'ın durumunu değiştirmez.
  - [x] **E.6B.0 Ayrı ekran süreci ve dış gözetmen** — `crates/windows-session/src/surface/{supervisor,process}.rs`. Tasarım: [ADR-0016 §19](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
    - `activity` (gözetmen): tek raporlayıcı kalır; pencere oluşturmaz; kendi salt okunur sorgusuyla `RESTRICTED` görünce `kindora-helper surface` başlatır; kalp atışıyla izler.
    - `surface` (ekran süreci): yalnız agent'ı okur, bir tanılama penceresi gösterir, pencere kapanınca çıkar. Rapor göndermez; SQLite ve DEV dosyasına dokunmaz.
    - Sahiplik süreç tanıtıcısı + `KILL_ON_JOB_CLOSE` Job Object; ekran süreci üstünü (exe yolu, oturum, oluşturulma zamanı) doğrular; oturum başına tek ekran süreci.
    - Dış watchdog: kanıt kaybı 5 sn, kalp atışı 3 sn, UI takılması 3 sn → süreç sonlandırılır. Gözetmen susarsa ekran süreci 5 sn'de kendiliğinden çıkar.
    - Denetim kanalında pencereyi gösteren veya açık tutan komut yoktur.
  - [ ] **E.6B.1 Tek monitörde tam boyutlu pencere ve kurtarma kabulü** — tasarım: [ADR-0016 §23](decisions/0016-yerel-kindora-kisitlamasi-poc.md). Kod ve teknik CI testleri tamam; **gerçek konsol kurtarma kabulü bekliyor (NOT RUN)**.
    - Bayrak: `kindora-helper activity --dev-restriction-surface --dev-surface-full-size`. Bayraksız davranış ve normal boyutlu mod değişmedi.
    - Pencere: birincil monitörün çalışma alanı; başlık çubuğu + kapatma düğmesi; `WS_EX_NOACTIVATE`; `TOPMOST` / popup / kanca / girdi engelleme / oturum kilidi yok (iş akışında kaynak denetimi).
    - Geçici Türkçe, çocuk dostu metin (`render_full`); nihai Filiz tasarımı değildir. Erişilebilirlik gereksinimleri ADR-0016 §23.3'te kayıtlı.
    - Yeni: `ci/p1e6b1-recovery-gate.ps1`, `ci/p1e6b1-full-size.ps1`, iş akışı `windows-p1e6b1`; dayanıklılık betiğinde `-FullSize`.
  - [x] **E.6B.0B Watchdog güvenilirliği (OBS-016)** — tasarım ve sınıflandırma: [ADR-0016 §22](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
    - DEV takılma işaret dosyalarını yalnız `surface-dev-flags` iş parçacığı okur (bayrak verilmezse başlatılmaz); UI yalnız atomik okur.
    - Sayaç kaydı denetleyici kilidi bırakıldıktan sonra yazılır; UI adım boşluğu kaydını sorgu iş parçacığı yazar.
    - UI yaşı = ileti döngüsünün canlılığı; zamanlayıcı adımlarının dağılımı ve gözetmenin kalp atışı aralıkları kaydedilir. Eşikler değişmedi.
    - Yeni DEV bayrağı `--dev-surface-stall-diag` (tanılama iş parçacığını takar; yalnız test). Yeni iş akışı `windows-p1e6b0b`.
    - Birlikte donma kararı: A seçeneği koşullu onaylandı (ADR-0016 §21.5); `TOPMOST` için geçerli değil.
  - [x] **E.6B.0A Agent sunucu kimliği, birlikte donma kararı, dayanıklılık** — tasarım: [ADR-0016 §20–§21](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
    - Kimlik: boru sahibi `LocalService` + SCM'de çalışan Kindora servisi (hesap, kendi süreci, helper klasöründeki agent dosyası) + sunucu PID'i = servis PID'i. Karar saf işlev: `crates/ipc-protocol/src/transport/server_identity.rs`.
    - Yalnız ekran rolleri (gözetmen ve ekran süreci) doğrular; doğrulanamayan sunucuya sorgu gönderilmez → ekran yok. Agent, protokol, boru DACL'i, servis kurulumu ve helper politikası değişmedi.
    - Birlikte donma: yalnız karar belgesi (§21); yeni süreç, servis veya görev eklenmedi.
    - Dayanıklılık: `windows-p1e6b0a-soak` (yalnız elle tetiklenir, varsayılan 60 dk).
  - [ ] **E.6B.1 Tek monitörde, en üstte olmayan tam boyutlu pencere + kurtarma yolları** — **başlamadı; ayrı onay.** Kabul kriterleri: ADR-0016 §19.11.
  - [ ] **E.6B.2 Çoklu monitör ve ölçek** — kodlandı, CI'da benzetimle test edildi, `main`'de (2026-12-24). Lenovo'da iki monitörde operatör bildirimi var ([plan §2B](plans/p1e6b1-lenovo-kabul.md)); M-09…M-13, birlikte donma ve gerçek oturum kapatma **NOT RUN** → nihai kabul değil. Tasarım: [ADR-0016 §24](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
  - [ ] **E.6B.3 `TOPMOST` ve odak** — **başlamadı; ayrı onay.** Taslak testler: ADR-0016 §18.9.
  - [x] **E.7 Masaüstünde salt okunur kısıtlama durumu** — kodlandı, macOS ve Windows CI'da test edildi (2026-12-25; `main` `ed1b2f5`); Windows'ta görünüm ve Lenovo NOT RUN. Sonuçlar aşağıda "Doğrulama sonucu (E.7)"; tasarım: [ADR-0016 §25](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
  - [ ] E.8…E.10 (plan §8) — başlamadı.
- **Bağımlılıklar:** TASK-009.
- **İlgili dosyalar:** `crates/restriction/`, `crates/restriction-store/`, `crates/restriction-control/`, `ci/p1e3-old-binary-v2.ps1`, `ci/p1e4-localservice-read.ps1`, `ci/p1e5a-agent-restriction.ps1`, `.github/workflows/windows-p1e3.yml`, `.github/workflows/windows-p1e4.yml`, `.github/workflows/windows-p1e5a.yml`, `crates/windows-agent/src/restriction.rs`, `docs/plans/p1e-proposal.md`, [ADR-0016](decisions/0016-yerel-kindora-kisitlamasi-poc.md), [BUG-011](solutions.md).
- **Doğrulama sonucu (E.1):**
  - **Windows CI `windows-p1e1`** (gerçek `CTRL_CLOSE_EVENT`): 3/3 CLEAN; Windows birim testi PASS.
  - **macOS:** kök Rust testleri, fmt, clippy (+ `windows-session` için Windows hedefi) PASS.
  - **P1.A–P1.D regresyonu (`658dbb3`):** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/41163273749), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/41163273806), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/41163273805), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/41163273863), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/41163273809) — hepsi PASS.
    - p1d'de zamanlanmış kurtarma yeniden geçti.
    - Bilinçli sonlandırma (kill) testinde `previous_exit=unclean` beklendiği gibi sürüyor; düzeltme yalnız temiz kapanışı etkiler.
- **Doğrulama sonucu (E.2, 2026-12-07):**
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace` PASS; `restriction` 22 test. Windows hedefli clippy (`restriction`, `windows-session`, `ipc-protocol`, `agent-core`) PASS.
  - **Windows CI (`686802a`):** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/47906190497), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/47906190414), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/47906190454), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/47906190403) PASS; `restriction` testleri Windows'ta da geçti.
    - [p1d 47906190475](https://github.com/mehmetakarim/Kindora/actions/runs/47906190475): Rust test adımında takıldı ve 75 dakikalık zaman aşımında **iptal edildi** (PASS değil). Kök neden E.2 kodu değil, P1.C'den kalan bir yarış durumu: [BUG-012](solutions.md). Aynı kod sonraki commit'in p1d çalıştırmasında geçti.
  - **NOT RUN (saf modülün kapsamı dışı):** gerçek Windows uykusu / yeniden başlatma / oturum kapanışı, boot kimliği, kısıtlama ekranı, servis kaybında ekranın kalkması, DEV dosyası ACL'i, SQLite v2, Lenovo.
- **Doğrulama sonucu (E.3, 2026-12-07):**
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace` PASS. `restriction` 23 test (yeni varsayılan için 1 senaryo eklendi), `restriction-store` 12 test.
  - **Zorunlu 18 madde → test** (`crates/restriction-store/tests/sqlite_v2.rs`):

    | Madde | Test |
    |---|---|
    | 1–4: geçiş, tablolar, satırlar, içerik karması | `t01_to_t04` |
    | 5: geçiş ortasında hata (iki ayrı adımda + gerçek SQLite hatası) | `t05` |
    | 6: ikinci geçiş | `t06` |
    | 7–9: bozuk JSON, eksik alan, bilinmeyen kayıt sürümü | `t07_t08_t09` |
    | 10: bilinmeyen SQLite sürümü | `t10` |
    | 11: atomik güncelleme | `t11` |
    | 12: `clear` tekrarı | `t12` |
    | 13: yazma hatası | `t13` |
    | 14: yeni dönem | `t14` |
    | 15–16: eski sürüm | `t15_t16` |
    | 17–18: kullanım süreleri | `t17_t18` |
    | Ek: örnek veritabanının gerçek v1 şemasıyla aynı olduğu | `t00` |

  - **Eski sürüm uyumluluğu:**
    - Depo kodu düzeyinde (agent'ın bugünkü deposu = P1.C/P1.D kodu, `584f4d1`'den beri değişmedi): v2 dosya bayt düzeyinde değişmedi; eski sürüm bellek içi çalıştı.
    - Yayımlanmış `p1d-windows-test.1` ikilisiyle: Windows CI (`windows-p1e3`), sonuç aşağıda.
  - **Windows CI (`2bba74e`) — altı iş akışının hepsi PASS:** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/47916267731), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/47916268222), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/47916267829), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/47916267744), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/47916267783), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/47916267728).
    - **`windows-p1e3`:** `restriction` 23 ve `restriction-store` 12 test Windows'ta geçti.
    - **Yayımlanmış `p1d-windows-test.1` ikilisi** (zip SHA-256 doğrulandı) şema v2 veritabanında:
      - `persistent=false`, `schema_version=2`, `DB_NEWER_SCHEMA found=2`.
      - Bir kayıt aralığından uzun çalıştıktan sonra dosyanın SHA-256'sı, içerik karması, `user_version` ve kısıtlama kaydı değişmedi; kenara alma yok.
    - **Önceki commit'in takılan `windows-p1d` çalıştırması:** E.3 ile ilgisi yok; P1.C'den kalan bir yarış durumu ([BUG-012](solutions.md), açık). Bu commit'te yeniden tetiklenmedi.
  - **NOT RUN:** gerçek Lenovo veritabanında geçiş (agent adaptörü kullanmıyor), güç kesintisinde geçiş, DEV dosyası, ekran, IPC.
- **Doğrulama sonucu (E.4, 2026-12-08):**
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, Windows hedefli clippy (`restriction`, `restriction-control`, `windows-session`, `ipc-protocol`, `agent-core`), `cargo test --workspace` PASS. `restriction-control`: 31 saf test PASS; Windows testleri bu platformda derlenmez (NOT RUN).
  - **Windows CI `windows-p1e4`** (doğrulama dalı `wp-b-p1e4`, yükseltilmiş süreç zorunlu; atlanan test yok): [47941879554](https://github.com/mehmetakarim/Kindora/actions/runs/47941879554) PASS.
    - Gerçek NTFS ve güvenlik tanımlayıcılarıyla 12 test:

      | Zorunlu madde | Test | Sonuç |
      |---|---|---|
      | Güvenli ACL'e sahip dosya kabul | `safe_acl_file_is_accepted` | PASS |
      | Düşük yetkili belirteçle yazma reddi | `low_privileged_token_cannot_modify_an_accepted_file` (yazma, ekleme, silme, yeniden adlandırma, yeni dosya → erişim reddedildi) | PASS |
      | — karşı örnek: yazma gerçekten açıksa ret | `low_privileged_write_access_is_real_and_is_rejected` | PASS |
      | Geniş yazma izni olan dosya | `broadly_writable_file_is_rejected` (Everyone, Users, Authenticated Users, LocalService, tek kullanıcı) | PASS |
      | Güvensiz üst klasör | `insecure_parent_folder_is_rejected`, `replacement_directory_made_by_a_low_privileged_user_is_rejected` | PASS |
      | Beklenmeyen sahiplik | `unexpected_ownership_is_rejected`, `null_dacl_is_rejected` | PASS |
      | Yeniden ayrıştırma noktası ve bağlantı saldırıları | `reparse_points_and_links_are_rejected` (dosya sembolik bağlantısı, klasör junction / sembolik bağlantı, üst bileşende junction, `..`, sabit bağlantı) | PASS |
      | Doğrulama sırasında dosya değiştirme | `file_cannot_be_modified_or_swapped_during_validation`, `file_open_for_writing_elsewhere_is_rejected_as_busy` | PASS |
      | Dosya erişim hatasında güvenli ret | `access_errors_are_rejected_safely` (klasör yok, okuma izni yok, `READ_CONTROL` yok, büyük dosya, geçersiz yol) | PASS |
      | LocalService güvenli dosyayı okur | `ci/p1e4-localservice-read.ps1` | PASS |

    - LocalService (gerçek `S-1-5-19` süreci, Zamanlanmış Görev): `load=ok apply 42 300`, `write_file=denied:5`, `create_file=denied:5`. LocalService'e yazma izni verilince: `load=error file_insecure: writable_by_untrusted: S-1-5-19`.
    - Bilgi (kabul ölçütü değil): çalıştırıcıda `C:\Program Files` altında hiçbir ACL ayarı yapılmadan oluşturulan klasör ve dosyanın sahibi Administrators idi ve dosya kabul edildi. Lenovo'da ayrıca ölçülmedi.
    - İlk CI turu ([47940957667](https://github.com/mehmetakarim/Kindora/actions/runs/47940957667)) 11 testte başarısız oldu: test klasörlerinde `icacls /inheritance:r` çalıştırıcı hesabının tam denetim iznini bırakmıştı ve değerlendirici klasörü (doğru olarak) reddetti. Ürün kodu değişmedi; test kurulumu SDDL ile birebir kurulacak şekilde düzeltildi ([NOTE-011](solutions.md)).
  - **Regresyon (Windows CI, `wp-b-p1e4`):** yedi iş akışının hepsi PASS (`66f5cbc`; sonraki commit'ler yalnız `ci/p1e4-localservice-read.ps1` ve belgeleri değiştirdi): [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/47941681189), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/47941688503), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/47941696798), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/47941703708), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/47941710408), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/47941719011), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/47941725890). `main` üzerindeki çalıştırmalar push sonrasında ayrıca izlenir.
  - **NOT RUN:**
    - Lenovo: gerçek `C:\Program Files\KindoraDev` sahipliği ve DACL'i; Windows 11 / Home.
    - Ayrı bir standart Windows hesabıyla oturum açarak deneme (düşük yetki kısıtlı belirteçle taklit edildi).
    - Agent entegrasyonu, dosya izleme, IPC, ekran, gerçek kısıtlama.
- **Doğrulama sonucu (E.5A, 2026-12-08):**
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, Windows hedefli clippy (SQLite'sız crate'ler), `cargo test --workspace` PASS (189 test).
  - **Zorunlu testlerin eşlemesi** (`R` = `restriction-store/tests/replay.rs`, `A` = `windows-agent/tests/restriction_runtime.rs`, `W` = Windows CI gerçek LocalService betiği):

    | Madde | Test | Sonuç |
    |---|---|---|
    | İlk geçerli `apply` kabul | R `first_valid_apply_…`, A `valid_request_restricts_…`, W | PASS |
    | Aynı istek tekrarında işlem yok | R `first_valid_apply_…` (119 tekrar), W | PASS |
    | Süre dolduktan sonra aynı dosya yeniden başlatmaz | R `the_same_file_does_not_restart_…`, A, W | PASS |
    | Agent yeniden başlayınca eski istek uygulanmaz | R `processed_requests_survive_an_agent_restart`, A `restarting_the_agent_…`, W | PASS |
    | Önceden işlenmiş eski kimlik reddedilir | R `older_ids_are_refused_…`, W (kimlik 41) | PASS |
    | Yeni geçerli istek kabul edilir | R, A, W (kimlik 43, 44) | PASS |
    | Tekrarlanan `release` güvenli | R `release_requests_are_replay_protected_…`, A, W | PASS |
    | Yazma hatası süreyi uzatmaz | R `a_write_failure_never_lets_…`, R `a_failed_release_write_cannot_…` | PASS |
    | Etkin kayıt temizlenirken replay kaydı korunur | R, A, W (`last_request_id=42 restricted=false`) | PASS |
    | DEV dosyası yokken kısıtlama yok | A `agent_start_never_restricts_…`, W | PASS |
    | Geçersiz JSON reddedilir | A `invalid_or_insecure_control_file_…`, W | PASS |
    | Güvensiz ACL reddedilir | A (benzetimli), W (gerçek: `Users` yazabiliyor) | PASS |
    | LocalService güvenli dosyayı okur | W (servis hesabı doğrulandı; kısıtlama uygulandı) | PASS |
    | Süreç başlangıcında benzersiz dönem | A `every_agent_start_gets_a_unique_epoch_…`, W (iki başlangıç, farklı kimlik) | PASS |
    | Agent yeniden başlayınca kısıtlama kalkar | A, W (`reason=epoch_changed`) | PASS |
    | Süre dolunca durum serbest | A, W (gerçek 15 sn) | PASS |
    | Bozuk SQLite güvenli ele alınır | A `unknown_or_broken_storage_…`, A `corrupt_restriction_record_…`, R `an_unreadable_record_…` | PASS |
    | Yedekleme başarısızsa migration yok | A `failed_backup_means_no_migration_…`, R `backup_failures_…` | PASS |
    | v1 verileri migration sonrası korunur | A `migration_takes_a_verified_backup_…`, R `backup_is_a_verified_consistent_snapshot_…` (WAL içeriği dahil), W | PASS |
    | Kısıtlama yokken P1.D ölçümü değişmez | A `agent_without_the_flag_measures_usage_exactly_as_before`, W (aşama 0), P1.A–D regresyonu | PASS |
    | Sınırlı yoklama / meşgul dosya | A `polling_is_slow_and_bounded`, A `busy_control_file_…` | PASS |
    | Saat müdahalesi fail-open | A `clock_tampering_…` | PASS |

  - **Windows CI `windows-p1e5a`** (doğrulama dalı `wp-e5a-agent`): [47957145103](https://github.com/mehmetakarim/Kindora/actions/runs/47957145103) PASS — Windows hedefli clippy, bütün birim/çalışma zamanı testleri ve gerçek `NT AUTHORITY\LocalService` servisiyle uçtan uca betik.
    - Aşama 0 (bayrak yok): güvenli ve geçerli bir `apply` dosyası varken bile kısıtlama, yedek veya geçiş olayı yok; şema v1.
    - Aşama 1 (`--dev-restriction`): `RESTRICTION_DISABLED reason=migration_not_enabled`; şema v1, yedek yok.
    - Aşama 2 (+ `--dev-restriction-migrate`): `DB_BACKUP_CREATED` → `DB_MIGRATED from=1 to=2` → `RESTRICTION_ENABLED`; yedek sağlam, şema v1, içerik karması olaydakiyle aynı ve önceki iki çalışmanın kayıtlarını içeriyor.
    - Dosya yok → kısıtlama yok. Bozuk JSON → `parse_error:invalid_json`; 1801 sn → `parse_error:duration_above_maximum`; `Users` yazabilen dosya → `file_insecure:writable_by_untrusted`. Hiçbiri kısıtlama başlatmadı; ret kayıtları yalnız kod taşıyor.
    - Kimlik 42, 15 sn: yoklamadan ~5 sn sonra `RESTRICTION_APPLIED`; `RESTRICTION_RELEASED reason=expired consumed_ms=16007`. Dosya yerinde kaldı: yeniden başlamadı, tekrar oynatma **bir kez** kaydedildi.
    - Servis yeniden başlatıldı: yeni dönem kimliği (`2b88…` → `f787…`), `last_request_id=42`, kısıtlama yok; ikinci yedek/geçiş yok. Dosya silinip aynı kimlikle yeniden oluşturuldu ve kimlik 41 denendi: uygulanmadı.
    - Kimlik 43 uygulandı; servis yeniden başlatılınca `reason=epoch_changed`, yeniden uygulanmadı. Kimlik 44 uygulandı; `release` 45 → `reason=dev_release`; yinelenen `release` etkisiz.
    - Son durum: şema v2, bütünlük tamam, `last_request_id=45 restricted=false`, depolama hatası yok, yedek değişmemiş; kullanım deposu v2'de kalıcı yazmayı sürdürdü (5 başlangıç / 5 duruş).
    - İlk iki CI turu betik kusuruyla başarısız oldu, ürün kodu değişmedi: [47956221654](https://github.com/mehmetakarim/Kindora/actions/runs/47956221654) (veritabanı yerinde açıldı; agent güvenli yönde bellek içi kaldı — [NOTE-012](solutions.md)) ve [47956800538](https://github.com/mehmetakarim/Kindora/actions/runs/47956800538) (PowerShell tek elemanlı dizi).
  - **Regresyon (Windows CI):** doğrulama dalı `wp-e5a-agent`, `e421de2` (sonraki commit yalnız belgeleri ve iş akışı tetikleyicisini değiştirdi). PASS: [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/47957910809), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/47957915537), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/47957921379), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/47957925718), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/47957930250), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/47957935685), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/47957940341).
    - **`windows-bug012`: 3 çalıştırmadan 2'si PASS, 1'i FAIL** — [47957945351](https://github.com/mehmetakarim/Kindora/actions/runs/47957945351) ilk denemede FAIL, aynı commit'te yeniden çalıştırma PASS; bağımsız çalıştırma [47960896394](https://github.com/mehmetakarim/Kindora/actions/runs/47960896394) PASS.
      - Düşen adım düzeltmeyi değil, **yayımlanmış eski P1.D helper'ıyla hatayı yeniden üretme gösterimini** ölçer: o turda eski helper yeniden bağlandı (`connections=2`) ve ikinci bağlantıda süreyi gösterdi; betik "hiç göstermemeli" beklediği için durdu. Düzeltilmiş helper turları o denemede çalışmadı.
      - Zamanlamaya bağlı bir test kusuru olarak kaydedildi ([OBS-013](solutions.md)); betik ve ürün kodu **değiştirilmedi** (ayrı karar).
    - **`main`, `936a16d` — dokuz iş akışının hepsi PASS (E.5A CI kabulü):** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/47962772963), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/47962773143), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/47962773421), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/47962772999), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/47962773121), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/47962772972), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/47962772953), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/47962773056), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/47962772976). P1.E.5B başlangıcında `gh run list --commit` ile bağımsız doğrulandı (2026-12-08). Geliştirme/CI kabulüdür; Lenovo kabulü değildir.
  - **NOT RUN:**
    - Lenovo: kurulum, gerçek veritabanında geçiş, gerçek uyku / yeniden başlatma sırasında kısıtlama.
    - Güç kesintisi sırasında yedek veya geçiş (SQLite transaction garantisine dayanır).
    - Ayrı bir standart Windows hesabıyla deneme.
    - `GET_RESTRICTION`, ekran, masaüstü gösterimi (kapsam dışı).
- **Doğrulama sonucu (E.5B, 2026-12-08):**
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, Windows hedefli clippy (SQLite'sız crate'ler), `cargo test --workspace` PASS (207 test; 18'i yeni).
  - **Uyumluluk ve durum eşlemesi** (`P` = `ipc-protocol` birim, `C` = `agent-core` birim, `H` = `windows-session/tests/restriction_client.rs` sahte agent, `A` = `windows-agent/tests/restriction_runtime.rs`, `E` = `windows-agent/tests/restriction_ipc_e2e.rs` gerçek süreçler, `W` = Windows CI gerçek LocalService betiği):

    | Madde | Test | Sonuç |
    |---|---|---|
    | 1. Yeni helper + yeni agent | H `agent_answers_are_passed_through_…`, E, W | PASS |
    | 2. Yeni helper + eski P1.D agent'ı | H `old_agent_is_unsupported_…`, W (yayımlanmış `p1d-windows-test.1` ikilisi) | PASS |
    | 3. Özellik kapalı → `DISABLED` | A `agent_thread_publishes_…`, A `ipc_status_distinguishes_disabled_reasons`, E, W | PASS |
    | 4. Özellik açık → `FREE` | A, E, W | PASS |
    | 5. Özellik açık → `RESTRICTED` | A (benzetimli kaynak + gerçek agent iş parçacığı), W (gerçek DEV dosyası) | PASS |
    | 6. Agent henüz hazır değil → `UNAVAILABLE`, aynı bağlantıda düzelir | C `get_restriction_is_read_only_…`, A `nothing_is_published_before_…`, E `not_ready_agent_…` (8 döngü, bağlantı kopmadan) | PASS |
    | 7. Agent yeniden başlatıldı → yeni dönem, `FREE` | A, E, W | PASS |
    | 8. Bağlantı koptu ve yeniden kuruldu | E (üç bağlantı), W | PASS |
    | 9. Bozuk / bilinmeyen / beklenmeyen yanıt | H `damaged_or_unexpected_answers_…` (15 durum), H `envelope_damage_…`; Windows CI'da da çalışır | PASS |
    | 10. Yetkisiz helper | C `unauthorized_peer_cannot_read_the_restriction_state`, W (başka klasördeki helper kopyası + yabancı süreç) | PASS |
    | Yalnız okuma | P `get_restriction_is_read_only_…`, C, H `snapshot_polling_only_reads_…`, W (15 sorgu: olay yok, son tarih değişmedi) | PASS |
    | Bayat anlık görüntü `RESTRICTED` sunulmaz | A `nothing_is_published_before_…` (ikinci bölüm) | PASS |
    | Önceki serbest bırakma nedeni etkin neden gibi görünmez | A `ipc_status_reflects_…`, W | PASS |
    | Hassas alan yok (yol, SID, dosya içeriği) | C, A, W | PASS |
    | Köprü satır sınırı (4096 bayt) | P `largest_snapshot_line_fits_the_bridge_limit` | PASS |
    | Köprü kapanınca agent ve ölçüm sürer | E, W | PASS |

  - **Windows CI `windows-p1e5b`** (doğrulama dalı `wp-e5b`): [48026299428](https://github.com/mehmetakarim/Kindora/actions/runs/48026299428) (`b8c7a99`) ve [48026502815](https://github.com/mehmetakarim/Kindora/actions/runs/48026502815) (`0c53dcd`) PASS — Windows hedefli clippy, protokol/yetkilendirme/helper testleri (bozuk yanıt dahil), agent çalışma zamanı ve süreç düzeyi testler, gerçek `NT AUTHORITY\LocalService` servisiyle uçtan uca betik.
    - Bayraksız servis: `DISABLED` / `not_enabled`; köprü anlık görüntüsü durumu ve kullanım süresini birlikte taşıdı; köprü `apply_restriction` / `release_restriction` isteklerini reddetti; kısıtlama, yedek veya geçiş olayı oluşmadı; şema v1 kaldı.
    - Servis durmuşken: helper bağlantı hatası (çıkış 3), durum yok; köprü `disconnected`.
    - `--dev-restriction --dev-restriction-migrate`: `FREE`; dönem etiketi tam kimliğin yalnız üst yarısı.
    - Geçerli DEV isteği (kimlik 42, 40 sn): `RESTRICTED`, `reason=dev_file`, `remaining_ms=40000`; 15 sorgudan sonra aynı kısıtlama, kalan süre yalnız azaldı (40000 → ~39000 ms), son tarih değişmedi, olay oluşmadı.
    - Yetkisiz: başka klasördeki helper kopyası çıkış 3 ve boş çıktı (`Unauthorized(ExeDirMismatch)`); yabancı süreç (PowerShell) hiçbir durum alamadı, agent 0 istek işledi. Durum değişmedi.
    - Süre doldu: `FREE`, `last_release_reason=expired`; değişmeyen dosya yeniden kısıtlamadı.
    - Kimlik 43 uygulandı, servis yeniden başlatıldı: köprü `disconnected`, servis kapalıyken anlık görüntü yok; yeniden başlayınca yeni dönem etiketi, `FREE`, `last_release_reason=epoch_changed`; köprü yeniden bağlandı ve `RESTRICTED` göstermedi.
    - Köprü kapandı: servis çalışmayı sürdürdü, motor hesaplamaya devam etti, etkinlik raporu kabul edildi, depolama sağlıklı (şema v2).
    - Yayımlanmış P1.D agent'ı + yeni helper: `UNKNOWN_COMMAND` → köprüde `UNSUPPORTED`, kullanım süresi gösterildi, yeniden bağlanma yok; eski agent o bağlantıda tam **bir** hata saydı (33 istek).
    - İlk iki CI turu **betik kusuruyla** başarısız oldu, ürün kodu değişmedi: [48024728123](https://github.com/mehmetakarim/Kindora/actions/runs/48024728123) (betik köprü çıktısını aralıksız okumuyordu; boru dolunca köprü yazmada bloke oldu — [NOTE-013](solutions.md)) ve [48025519183](https://github.com/mehmetakarim/Kindora/actions/runs/48025519183) (betik, bildirilen günlük toplamın saniyeler içinde büyümesini bekliyordu; motor süreyi gecikmeli atar).
  - **Regresyon (Windows CI), doğrulama dalı `wp-e5b`, `05de352`** (sonraki commit'ler yalnız CI betiklerini değiştirdi) — PASS: [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48024753708), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48024758479), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48024765546), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48024772528), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48024780340), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48024786050), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48024791579), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48024796680), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48024803398).
  - **`main`, `e1a3ae6` — on iş akışının hepsi PASS:** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48028682803), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48028682806), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48028683009), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48028682933), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48028682764), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48028682987), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48028682883), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48028682882), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48028682771), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48028682706). Geliştirme/CI kabulüdür; Lenovo kabulü değildir. Bu sonuçları kaydeden commit yalnız belge değiştirir; onun çalıştırmaları ayrıca izlenir.
  - **NOT RUN:**
    - Lenovo: kurulum ve gerçek cihazda `GET_RESTRICTION`; gerçek uyku/uyanma sırasında bayat anlık görüntü davranışı (yalnız benzetimle sınandı).
    - Ayrı bir standart Windows hesabı; Windows Home; %125/%150 ölçek.
    - Bozuk IPC yanıtı gerçek agent'la (agent bozuk yanıt üretemez; sahte agent testleriyle sınandı, Windows CI'da da çalıştı).
    - Masaüstü gösterimi (E.7) ve kısıtlama ekranı (E.6; sonradan E.6A olarak yapıldı) — E.5B'de kapsam dışıydı; masaüstü arayüzü değiştirilmedi.
- **Doğrulama sonucu (E.7 masaüstünde salt okunur kısıtlama durumu, 2026-12-25)** — dal `wp-e7` (`main` `5674839` üzerinden); **2026-12-25'te `main`'e fast-forward ile birleştirildi (aşağıda). Lenovo'da çalıştırılmadı.** Tasarım: [ADR-0016 §25](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
  - **Commit'ler:** `f5a0b00` (kod, testler, iş akışı), `dcd3349` (yalnız test betiği düzeltmesi), ardından belge commit'i.
  - **macOS (Node 24, Rust 1.94):** ön yüz `npm run check` PASS (Prettier, ESLint, vue-tsc, Vitest **94 test / 5 dosya**, derleme); masaüstü Rust `cargo fmt --check`, `clippy -D warnings`, **19 test** PASS. Tarayıcıda (demo kaynağı) kart 959 px ve 720 px genişlikte görüldü; 720 px'te yatay taşma yok (`scrollWidth` = 720). Bu, Windows WebView2 kanıtı değildir.
  - **Yeni testler:**

    | Konu | Test |
    |---|---|
    | Beş durumun ayrı anlamı, danger tonu yok | `restriction.spec.ts` "gives each restriction state its own meaning" |
    | Durum geçişleri (FREE → RESTRICTED → FREE) | `restriction.spec.ts` "walks through…"; Rust `restriction_follows_the_agent_through_every_state` |
    | Yeniden bağlantı: veri kalkar, agent'ın yeni değeri gelir | `restriction.spec.ts` "drops usage and the break on disconnect…"; Rust `restriction_is_dropped_with_the_link_and_returns_after_reconnect`, `restriction_states_flow_through_and_survive_a_reconnect` (sahte helper süreciyle; yalnız Unix) |
    | Hatalı IPC yanıtları | `validate.spec.ts` (17 bozuk kısıtlama, 14 bozuk kullanım süresi, 9 bozuk görünüm, döngüsel nesne); `restriction.spec.ts` "survives malformed payloads…"; Rust `inconsistent_restriction_is_shown_as_unavailable_never_as_free` (7 durum), `old_helper_without_the_field_is_unsupported` |
    | Geri sayım: agent değeri aşılmaz, bayat anlık görüntüde durur, mola kendiliğinden bitmez | `restriction.spec.ts` "restriction countdown" bölümü + "counts down between snapshots…", "keeps RESTRICTED when snapshots stop…" |
    | Agent yokken sahte veri yok | `restriction.spec.ts` "shows no usage figures without the agent" |
    | Salt okunur: kartta denetim yok | `restriction.spec.ts` "offers no control…" |
    | Konsola veri yazılmaz | `restriction.spec.ts` "never writes usage or restriction data to the console" |
    | Ön yüze istek numarası / dönem etiketi / son tarih gitmez | Rust `restriction_follows_the_agent_through_every_state` |

  - **Windows CI `windows-p1e7`** (ön yüz denetimleri, masaüstü Rust, release derleme, gerçek LocalService agent'ı + helper köprüsü + gerçek Tauri penceresi; [ci/p1e7-desktop-restriction.ps1](../ci/p1e7-desktop-restriction.ps1)):
    - `f5a0b00`: [51668930556](https://github.com/mehmetakarim/Kindora/actions/runs/51668930556) **FAIL** — test betiği kusuru (Windows PowerShell 5.1 tek sonuçlu işlev dönüşünü dizi yapmaz; `.Count` boş). Ön yüz ve Rust adımları PASS; masaüstü gerçek agent'tan `FREE` göstermişti. Ürün kodu değişmedi.
    - `dcd3349`: [51670281905](https://github.com/mehmetakarim/Kindora/actions/runs/51670281905) **PASS**. Windows'ta Vitest 5 dosya PASS; masaüstü Rust **13 test** (sahte helper süreçli 6 gözetmen testi yalnız Unix'te çalışır).

    | Senaryo | Sonuç |
    |---|---|
    | T-01 Masaüstü helper köprüsüyle bağlanır, `FREE` | PASS |
    | T-02 DEV uygula → `RESTRICTED` (geçiş başına tek kayıt satırı) | PASS |
    | T-03 Kısıtlama sürerken agent durur → durum düşer; yeniden başlayınca agent'ın şimdiki değeri | PASS |
    | T-04 DEV kaldır → `FREE` | PASS |
    | T-05 15 sn'lik kısıtlama agent'ta biter → `RESTRICTED`, sonra istek olmadan `FREE` | PASS |
    | T-06 Kısıtlama ekranı yok, DEV dosyasına yazma yok, tek köprü helper'ı, kayıtta süre / kullanım verisi yok | PASS |
    | T-07 Bayraksız agent → `DISABLED` (`not_enabled`) | PASS |
    | T-08 Pencere kapanınca helper çıkar, servis çalışmaya devam eder | PASS |

    - Ölçümler (tek çalıştırma, dağılım değildir): uygula → masaüstü `RESTRICTED` 1241 ms; kaldır → `FREE` 1646 ms (agent olayı görüldükten sonra); agent durdu → durum düştü 612 ms.
    - Gözlem: kısıtlama sürerken agent yeniden başlatılınca agent `FREE` bildirdi (yeni çalışma dönemi; ADR-0016 §16); masaüstü aynısını gösterdi.
  - **Regresyon (`f5a0b00`, elle tetiklendi; `dcd3349` yalnız test betiğini değiştirir):** [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51668947426), [lenovo-l0](https://github.com/mehmetakarim/Kindora/actions/runs/51668952747), [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51668957172), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51668962414), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51668968048), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51668978106), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51668983674), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51668988539), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51668994268), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51668999211), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51669005338), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51669009627), [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51669014548), [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51669019133), [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51669023588), [p1e6b2](https://github.com/mehmetakarim/Kindora/actions/runs/51669028310), [p1e6b2-package](https://github.com/mehmetakarim/Kindora/actions/runs/51669032802) — 17 PASS; `windows-p1d` [51668973122](https://github.com/mehmetakarim/Kindora/actions/runs/51668973122): PASS → **18 / 18 PASS**.
  - **NOT RUN:** Windows'ta kartın görünümü (metin, yerleşim, %125 / %150 ölçek); Lenovo; standart kullanıcı hesabı; uyku / kilit / kullanıcı değiştirme sırasında gösterim; `UNAVAILABLE` ve `UNSUPPORTED`'ın gerçek agent'la uçtan uca üretimi (birim testleriyle sınandı; E.5B CI'ı köprü düzeyinde kapsar); arka plan helper'ı ve ekran süreci çalışırken masaüstü (iki süreç birlikte); 30 dakikadan uzun açık pencere.
  - **`main` birleştirmesi (2026-12-25, kullanıcı onayıyla):** `wp-e7` `main`'e **fast-forward** ile alındı (`5674839` → `ed1b2f5`; birleştirme commit'i yok, force push yok, geçmiş yeniden yazılmadı). Lenovo'da kurulum ve yeni manuel test **yapılmadı**; E.6B.1 / E.6B.2 açık senaryoları NOT RUN olarak duruyor.
  - **Windows CI, `main` `ed1b2f5` — 19 / 19 PASS:** [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51755825162) · [lenovo-l0](https://github.com/mehmetakarim/Kindora/actions/runs/51755824704) · [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51755824885) · [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51755824650) · [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51755824936) · [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/51755824882) · [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51755824750) · [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51755824969) · [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51755824757) · [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51755824764) · [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51755824689) · [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51755824700) · [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51755824661) · [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51755824727) · [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51755824797) · [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51755825091) · [p1e6b2](https://github.com/mehmetakarim/Kindora/actions/runs/51755824686) · [p1e6b2-package](https://github.com/mehmetakarim/Kindora/actions/runs/51755824743) · [p1e7](https://github.com/mehmetakarim/Kindora/actions/runs/51755824657)
  - **Yeni masaüstü EXE'li test paketi (prerelease değildir):** `Kindora-P1E6B2-Windows-x64` (ad değişmedi; içerik `ed1b2f5`), çalıştırma [51755824743](https://github.com/mehmetakarim/Kindora/actions/runs/51755824743), [artifact](https://github.com/mehmetakarim/Kindora/actions/runs/51755824743/artifacts/17836787196) (2027-01-24'e kadar saklanır; indirmek GitHub oturumu ister). Paket iş akışının güncelleme senaryosu (şema v2 verisi korunur, geri dönüş; sentetik) bu çalıştırmada PASS. Agent ve helper kaynağı E.7'de değişmedi; EXE karmaları yine de `2ca45a1` paketinden farklıdır (yeniden derleme). Önceki `2ca45a1` paketi Lenovo'da kullanılan pakettir; bu paket Lenovo'da **kurulmadı**. Bu kaydı ekleyen belge commit'inin çalıştırması aynı adla yeni bir artifact üretir (karmaları farklıdır); teslim edilen `ed1b2f5` paketidir.

    | Dosya | SHA-256 |
    |---|---|
    | `Kindora-P1E6B2-Windows-x64.zip` | `d5dbebdfc4de5ec3f836cd032b26cc9aea0554ec52c0c93f6af813ad7d03e1c9` |
    | `kindora-agent.exe` | `3306faca836ba917a970a866da8227a30635e408b19a3c84ae62dbb3c48aefc6` |
    | `kindora-helper.exe` | `04e060982c60284d8de31d7ecadff81948da441e0d93d275a7805f15ce412a42` |
    | `kindora-desktop.exe` | `cf269cc13d6ec3e8c4a925e85a194b614fa452902450520904dbf0b4e37dcbba` |
- **Doğrulama sonucu (E.6B.2 `main` birleştirmesi ve Windows test paketi, 2026-12-24)** — kullanıcı onayıyla; dal sonuçlarından (aşağıdaki blok) ayrıdır. **Lenovo'da hiçbir şey çalıştırılmadı; kurulum onaylı değil.**
  - **Birleştirme:** `main` `e4e15ed` → `wp-e6b2` `0f521d9` (ileri sarma) → `wp-lenovo-l0` `38a9820` (birleştirme commit'i `1374b2d`; `brain.md` çakışması iki taraf korunarak çözüldü, `docs/tasks.md` ve `docs/solutions.md` kendiliğinden birleşti). Force push yok.
  - **`wp-lenovo-l0`'dan alınanlar:** dört araç (`packaging/p1e6b1-lenovo/`), kabul planı ve envanter / yedek kayıtları ([plan](plans/p1e6b1-lenovo-kabul.md); operatör bildirimi §2A), NOTE-012 ek kanıtı, araçların sentetik doğrulaması (`ci/p1e6b1-lenovo-tools.ps1`, `windows-lenovo-l0` — artık `main`'de çalışır: paketle dağıtılan betikler her commit'te sınanır). Taşınmayan: geçici dalın kendisi, çalıştırma çıktıları.
  - **Yeni (ürün kodu değişmedi):** [packaging/p1e6b2/README-TEST-TR.md](../packaging/p1e6b2/README-TEST-TR.md) (güncelleme, çoklu monitör testi, geri dönüş), [ci/p1e6b2-package-update.ps1](../ci/p1e6b2-package-update.ps1), iş akışı `windows-p1e6b2-package`. Yeni şema geçişi yok. P1.D kurulum betikleri değişmedi.
  - **Varsayılanlar:** kısıtlama özelliği ve monitör başına pencere kapalı; `--dev-restriction`, `--dev-restriction-surface`, `--dev-surface-full-size` davranışı aynı (U-04 ve regresyon).
  - **macOS (`main`):** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace` PASS.
  - **`windows-p1e6b2-package`:** [51607847462](https://github.com/mehmetakarim/Kindora/actions/runs/51607847462) **FAIL** (`e3fd393`) — U-01…U-05 PASS, U-06'da **test kusuru**: test, geri yüklemeden önce agent'ı yeniden başlatıp veritabanını değiştiriyor, sonra kenara alınan kopyayı eski karmayla karşılaştırıyordu (betikler ve ürün kodu değişmedi). Düzeltmeyle [51609401842](https://github.com/mehmetakarim/Kindora/actions/runs/51609401842) **PASS** (`2ca45a1`). İlk FAIL silinmiş sayılmaz.

    | # | Senaryo (paketin kendi betikleriyle; sentetik veri, tek sanal ekran 1024 × 768) | Sonuç (`2ca45a1`) |
    |---|---|---|
    | U-01 | Paketten kurulum; belgelenen yolla v1 → v2; bir istek işlendi (`last_request_id=7002`) | PASS |
    | U-02 | Güncelleme: DEV kapat → soğuk yedek → `install-kindora-test.ps1` yeniden. Geçiş yok, agent yedeği yok, yeni `.bak` yok; şema v2, `integrity=ok`, `last_request_id` aynı, önceki agent başlangıçları duruyor (4 → 8); servis bayraksız; kurulu EXE'ler = paket | PASS |
    | U-03 | DEV açma, taze yedekle ve `-AllowMigration` **olmadan**: geçiş yok, durum `FREE` | PASS |
    | U-04 | Varsayılan helper bayrakları: tek normal pencere (`104 104 624 404`), `windows=normal`; DEV release ile kalktı | PASS |
    | U-05 | `--dev-surface-all-monitors`, gerçek monitör listesi (`source=windows`): tek pencere = çalışma alanı (`0 0 1024 728`), odak almadı; DEV release ile kalktı | PASS |
    | U-06 | Geri dönüş: G-A, sonra G-C (`-RestoreProgram`): değiştirilen veri `replaced-…` altında sağlam (`last_request_id=7023`), canlı veri yedeğe eşit (`7002`), servis kalıcı | PASS (ilk çalıştırmada FAIL) |

  - **Regresyon, `main` `e3fd393` — 17 / 17 PASS** (paket iş akışı hariç): [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51607847240) · [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51607847108) · [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51607847244) · [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/51607847249) · [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51607847146) · [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51607847349) · [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51607847141) · [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51607847241) · [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51607847276) · [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51607847247) · [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51607847543) · [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51607847176) · [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51607847248) · [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51607847383) · [p1e6b2](https://github.com/mehmetakarim/Kindora/actions/runs/51607847353) · [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51607847105) · [lenovo-l0](https://github.com/mehmetakarim/Kindora/actions/runs/51607847145).
  - **Regresyon, `main` `2ca45a1` — 17 / 17 PASS:** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51609401722) · [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51609401587) · [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51609401764) · [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/51609401598) · [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51609401715) · [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51609401590) · [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51609401633) · [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51609401659) · [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51609401652) · [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51609401597) · [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51609401643) · [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51609401692) · [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51609401626) · [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51609401741) · [p1e6b2](https://github.com/mehmetakarim/Kindora/actions/runs/51609401843) · [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51609401711) · [lenovo-l0](https://github.com/mehmetakarim/Kindora/actions/runs/51609401858). `windows-lenovo-l0`: 27 PASS, 2 NOT RUN (yükseltilmemiş kabuk; görev + helper varken envanter).
  - **Teslim paketi (prerelease değildir):** `Kindora-P1E6B2-Windows-x64`, commit `2ca45a1`, çalıştırma [51609401842](https://github.com/mehmetakarim/Kindora/actions/runs/51609401842), [artifact](https://github.com/mehmetakarim/Kindora/actions/runs/51609401842/artifacts/17777967554) (2027-01-23'e kadar saklanır; indirmek GitHub oturumu ister; indirilen dosya içinde ZIP, `.sha256` ve `SHA256SUMS.txt` bulunur). Sonraki commit'lerin çalıştırmaları aynı adla yeni artifact üretir (karmaları farklıdır); teslim edilen budur.

    | Dosya | SHA-256 |
    |---|---|
    | `Kindora-P1E6B2-Windows-x64.zip` | `31eeea7cb5d9751e2e859243e5fdf5f6b0599e33c2c7d2bc4e9be3f1648d263c` |
    | `kindora-agent.exe` | `cf4e85901bde112812a0e935d1d610fa287f5fd1c71645174ba9bf48b448f54c` |
    | `kindora-helper.exe` | `65b288628bf342091605bb929c4b1e6ee502d5fccb194966ed0fac6167c6ea1f` |
    | `kindora-desktop.exe` | `0280fea76d13b4daf55a4ed231c3efd41b8ae0bde53eeea43719806c703814a7` |
    | `install-kindora-test.ps1` | `3686fd598782b16016a244ecf2bff7fa0c75202ca80e296d452d4f8d7afee870` |
    | `uninstall-kindora-test.ps1` | `151bcac7d697008ab8071bdfcf4a95409102e6bd7bab1abefb6ca6a0e635ab9e` |
    | `status-kindora-test.ps1` | `fa2e6923340e0345a41a4cf2437caeaff4afb6f89a2b49bd7805ed17a3e9a971` |
    | `inventory-kindora-lenovo.ps1` | `3795593eb3e4f5495968394582e81cd4a41cdd202975f8509d318f301dad0c61` |
    | `backup-kindora-lenovo.ps1` | `c3bacda1dac1968d4927f4666d50c8532a443814531e21cabf986e4e9118bed9` |
    | `dev-mode-kindora-lenovo.ps1` | `11dc208c93a7898ecc495744c238acae8337f1d4918e450af9f89362cbc958e8` |
    | `restore-kindora-lenovo.ps1` | `bb98eb2f61ea878ee80755ad2afe16da9af55d203fa5de899ad151d6aa37bff4` |
    | `README-TEST-TR.md` | `5f773e0cd87e6fe83e4ecda1cc9dae960215a43077d995b5a95c531075974977` |
    | `BUILD-INFO.txt` | `bf10defe81b74a0c0727c381b42daafccedd42e23d48573a87a58acd3fa9d692` |

  - **NOT RUN (PASS sayılmaz):** Lenovo'da bu paketle herhangi bir adım; Lenovo'daki E.6B.1 (`e4e15ed`) ikililerinin üzerine güncelleme (CI aynı ikililerin üzerine güncelledi); gerçek veritabanı; oturum açılışı görevi kuruluyken güncelleme; ikinci fiziksel monitör ve %125 ölçek (E.6B.2 bloğundaki liste aynen geçerli); rehberdeki M-01…M-13; yükseltilmemiş kabukta helper'ın `--dev-surface-all-monitors` ile başlatılması.
- **Doğrulama sonucu (E.6B.2, 2026-12-23)** — dal `wp-e6b2` (`main` `e4e15ed` üzerinden); önceki aşamaların sonuçlarından ayrıdır. **Bu blok dal sonuçlarıdır (o tarihte `main`'de değildi); birleştirme ve paket yukarıdaki blokta. Lenovo'da çalıştırılmadı.**
  - **Başlangıç:** `main` `e4e15ed` 15 / 15 PASS. Kullanıcı talimatı: E.6B.2 kodu izole geliştirilir; E.6B.1'in nihai kabul şartı (ADR-0016 §23.7) değişmez.
  - **Operatör bildirimi (Lenovo, E.6B.1 ikilileri; bu depodan doğrulanamaz):** Windows 11 Pro 26H2; 2560×1600 @%125 (çalışma alanı 2560×1540) + 1920×1080 @%100 (1920×1032); SQLite v2 geçişi, LocalService agent, DEV uygula/kaldır, L1 ve L2 temel testleri, fiziksel Alt+Tab, Ctrl+Shift+Esc, Ctrl+Alt+Del, X ve serbest bırakma başarılı. **Birlikte donma, gerçek oturum kapatma ve diğer bazı kurtarma senaryoları NOT RUN** → E.6B.1 nihai PASS **değildir**.
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, Windows hedefli clippy (`windows-session`, `ipc-protocol`), `cargo test --workspace` PASS (yerleşim kuralları: `surface/layout.rs`, 17 birim testi). Gerçek pencere testleri macOS'ta çalışmaz.
  - **`windows-p1e6b2`: [51427058350](https://github.com/mehmetakarim/Kindora/actions/runs/51427058350) PASS** (`3a75369`). İlk deneme [51425404059](https://github.com/mehmetakarim/Kindora/actions/runs/51425404059) **FAIL** (`5549ce0`) — test kusuru: sayaç, pencereler yerleştikten hemen sonra artıyor, test beklemeden okuyordu (17 testten 1'i; ürün kodu değişmedi). İlk FAIL silinmiş sayılmaz.
    - Kaynak denetimi: kanca, girdi engelleme, `TOPMOST`, oturum kilidi, odak alma (`SetForegroundWindow` vb.) çağrısı yok; her `SetWindowPos` sıra ve odağı korur.
    - Biçim, Windows Clippy ve çalışma alanının bütün Rust testleri PASS. Gerçek pencere testleri (`surface_window.rs`, 17 test; 8'i yeni).
    - **Gerçek olan / benzetilen:** runner'da tek sanal ekran var (1024×768, çalışma alanı 1024×728, %100). İkinci ve üçüncü monitör ile DPI değerleri DEV/CI benzetim dosyasıyla verildi (monitörler gerçek çalışma alanının parçaları). Pencereler, süreçler, agent, watchdog'lar, süreler ve **çalışma alanı ile çözünürlük değişikliği gerçektir.**

    | # | Test (görev listesi) | Sonuç |
    |---|---|---|
    | 1 | Tek monitör regresyonu | PASS — `windows-p1e6b1` dalda yeniden PASS (20 senaryo + ön kapı); `--dev-surface-full-size` iki (benzetilmiş) monitörde **tek** pencere açtı, ana monitör değişince onu izledi; normal pencere 520×300 |
    | 2 | İki monitör | PASS (benzetim) — monitör başına bir pencere: 0,0 614×728 ve 614,0 410×728; taşma yok; `TOPMOST` değil, odak almadı, başlık çubuğu + X; ileti döngüleri yanıt verdi. Üç monitör: `surface_window.rs` |
    | 3 | Farklı DPI ölçekleri | PASS (benzetim: 96 / 120 / 144) — her pencere monitörünün DPI'ını taşıdı; süreç `per_monitor_v2`; yazı alt sınırları birim testiyle. **Gerçek ölçekte çizim NOT RUN** |
    | 4 | Monitör ekleme / çıkarma | PASS (benzetim) — çıkarılan monitörün penceresi 234 ms'de kalktı, eklenen 204 ms'de açıldı; aynı süreç, kalan pencere aynı tanıtıcı. Gerçek tak-çıkar **NOT RUN** |
    | 5 | Ana monitör değişimi | PASS (benzetim) — 172 ms; pencereler monitörlerini izledi. Gerçek ayar değişikliği **NOT RUN** |
    | 6 | Çözünürlük değişimi | PASS — **gerçek** 1024×768 → 800×600: pencere 343 ms'de yeni çalışma alanını (800×560) kapladı, `reason=display_change`; geri alındı. Benzetimde ölçekle birlikte 188 ms |
    | 7 | Pencerelerin yeniden konumlanması | PASS — **gerçek** çalışma alanı değişikliği (`SPI_SETWORKAREA`): 161 ms, `reason=setting_change`. Gerçek görev çubuğunu taşıma / otomatik gizleme **NOT RUN** |
    | 8 | Tüm pencerelerin serbest bırakılması | PASS — DEV `release` 1 064 ms; süre doldu: son tarihten 1 506 ms; biri kapatılınca hepsi 7 ms'de kalktı ve 8 sn yeniden açılmadı (çıkış 20) |
    | 9 | Ekran süreci çökmesi | PASS — iki pencere < 20 ms'de kalktı; 2 337 ms sonra iki monitörde yeniden |
    | 10 | Agent ve helper bağlantı kaybı | PASS — agent durdu: 1 097 ms; yeniden başlayınca 8 sn pencere yok. Helper dondu: 5 086 ms (çıkış 22). Helper sonlandı: 39 ms (Job Object) |
    | 11 | Yanlış watchdog sonlandırması yok | PASS — tek süreçte 22 düzen değişikliği: 0 çıkış, 0 öldürme, 0 watchdog eylemi; en uzun UI adım aralığı 275 ms. Gerçek takılma ayrı: UI 4 sn takıldı → 3 294 ms'de `ui_stalled` (eşik değişmedi); süreç dondu → 2 833 ms `heartbeat_lost` |
    | 12 | Kullanım süresi kesintisiz | PASS — düzen değişiklikleri boyunca +20 sn / 19 sn; çökme +12 / 12; UI takılması +6 / 6; aynı raporlayıcı kirası |

  - **Dayanıklılık (monitör başına pencere, iki benzetilmiş monitör; her döngüde bir monitör çıkarılıp eklendi):** üç bağımsız 60 dakikalık çalıştırma (dal `wp-e6b2`, `3a75369`; her biri 12 uygulama/kaldırma döngüsü, 24 düzen değişikliği; ayrı runner'larda). Karşılaştırma: E.6B.1 tam boyut (yukarıdaki blok).

    | Ölçüm | [51429389980](https://github.com/mehmetakarim/Kindora/actions/runs/51429389980) | [51429403934](https://github.com/mehmetakarim/Kindora/actions/runs/51429403934) | [51429416900](https://github.com/mehmetakarim/Kindora/actions/runs/51429416900) | E.6B.1 (üç çalıştırma) |
    |---|---|---|---|---|
    | Sonuç | PASS | PASS | PASS | PASS |
    | Süre | 3750 sn | 3711 sn | 3737 sn | 3719–3741 sn |
    | Ekran süreci / kısıtlama; tam boyutla gösterim | 12 / 12; 12 | 12 / 12; 12 | 12 / 12; 12 | 12 / 12; 12 |
    | Düzen değişikliği (istenen / uygulanan); yanlış yerleşim | 24 / 24; 0 | 24 / 24; 0 | 24 / 24; 0 | — |
    | Enjekte edilmemiş watchdog sonlandırması (dış / süreç içi) | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
    | Örneklerde beklenmeyen pencere durumu | 0 | 0 | 0 | 0 |
    | Helper → agent bağlantısı | 2 | 2 | 2 | 2 |
    | UI adımı; aralık ≤ 250 / ≤ 500 / > 500 ms | 14 535; 14 480 / 43 / 0 | 14 409; 14 373 / 24 / 0 | 14 470; 14 429 / 29 / 0 | 14 358–14 471; > 500 ms: 0 |
    | En uzun adım aralığı; en uzun tek adım | 450 ms; 235 µs | 362 ms; 292 µs | 366 ms; 90 µs | 302–426 ms; 132–264 µs |
    | En yüksek UI yaşı (eşik 3000 ms) | 329 ms | 245 ms | 239 ms | 267–287 ms |
    | Kalp atışı: alınan; en uzun aralık; 1 sn'yi aşan | 5944; 504 ms; 0 | 5891; 501 ms; 0 | 5911; 503 ms; 0 | 5875–5917; ≤ 508 ms; 0 |
    | Açılma gecikmesi (en az / ortanca / en çok) | 415 / 877 / 1342 ms | 432 / 835 / 1335 ms | 522 / 685 / 846 ms | 283–723 / 799–850 / 1222–1314 ms |
    | Kullanım süresi (etkin / toplam / duvar saati) | 3744 / 3748 / 3750 sn | 3706 / 3710 / 3711 sn | 3731 / 3735 / 3737 sn | fark ≤ 5 sn |
    | CPU (agent / helper) | 1,02 / 3,09 sn | 0,64 / 1,18 sn | 0,38 / 0,48 sn | 0,53–0,70 / 1,59–2,06 sn |
    | Agent özel bellek (temel → son; en yüksek) | 2440 → 2636; 2688 KB | 2392 → 2688; 2736 KB | 2372 → 2376; 2684 KB | en yüksek 2684–2752 KB |
    | Helper özel bellek (temel → son; en yüksek) | 1552 → 1488; 1552 KB | 1524 → 1496; 1540 KB | 1516 → 1488; 1532 KB | en yüksek 1480–1524 KB |
    | Tanıtıcı (agent; helper) | 174 → 172; 164 → 159 | 174 → 172; 164 → 159 | 174 → 172; 164 → 159 | 174 → 172; 163 → 158 |

    - Kabul koşulu (enjekte edilmemiş watchdog sonlandırması 0, beklenmeyen pencere durumu 0): **üçünde de karşılandı**; başarısız veya yeniden çalıştırılan dayanıklılık çalıştırması yok. E.6B.1'e göre anlamlı fark yok (helper'da +1 tanıtıcı; ilk çalıştırmada helper CPU'su 3,09 sn = tek çekirdeğin %0,08'i).
    - Ölçülmeyen: ekran sürecinin kendi CPU / bellek / GDI nesnesi tüketimi (süreç her kısıtlamada yeniden başlar); iki gerçek monitörde dayanıklılık.
  - **Regresyon (Windows CI), dal `wp-e6b2` `3a75369`: 15 / 15 PASS** — [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51429283540), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51429290656), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51429299878), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/51429307926), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51429315443), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51429322111), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51429328619), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51429334487), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51429340019), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51429345795), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51429351749), [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51429359570), [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51429365741), [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51429376142), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51429382633).
  - **Kabul durumu:**
    - **Teknik CI kabulü (izole, benzetimle): PASS** — 12 testin hepsi yukarıdaki kapsamla; gerçek donanım gerektiren kısımlar NOT RUN.
    - **Gerçek çoklu monitör kabulü (Lenovo): NOT RUN.** E.6B.2 "test edildi" durumu yalnız Windows CI + benzetim içindir.
    - **E.6B.1 nihai durumu değişmedi:** tamamlanmadı (ADR-0016 §23.7). Geçiş koşulları: ADR-0016 §24.9.
  - **NOT RUN (PASS sayılmaz):**
    - İkinci fiziksel monitör; tak-çıkar / dock; Windows ayarlarından ana ekran değişimi; dikey veya üst-alt düzen; ikiden çok gerçek monitör.
    - Gerçek %125 / %150 ölçek ve o ölçekte okunabilirlik; ölçeğin oturum açıkken değiştirilmesi.
    - Gerçek görev çubuğunu taşıma / boyutlandırma, otomatik gizleme, her monitörde görev çubuğu.
    - Birden çok pencere açıkken birlikte donma; bir kişinin iki monitörde Alt+Tab / Görev Yöneticisi / Ctrl+Alt+Del / X kullanması.
    - Oturum kapatma, kullanıcı değiştirme, kilit, uyku, uzak masaüstü, tam ekran uygulamalar.
    - Lenovo (E.6B.2 ikilileri hiç kurulmadı).
- **Doğrulama sonucu (E.6B.1, 2026-12-23)** — önceki aşamaların sonuçlarından ayrıdır; normal pencere sonuçları tam boyut için kanıt sayılmadı:
  - **Başlangıç:** `main` `75a7ae6` 14 / 14 PASS.
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, Windows hedefli clippy (`windows-session`, `ipc-protocol`), `cargo test --workspace` PASS. Gerçek pencere ve süreç testleri macOS'ta çalışmaz.
  - **Güvenlik ön kapısı (normal pencere; tam boyuttan önce): [51291045998](https://github.com/mehmetakarim/Kindora/actions/runs/51291045998) PASS.** Gözetmen ve ekran süreci birlikte donmuş, agent `FREE`: pencere 20 sn sonra duruyor (beklenen); başka pencere üstüne geldi; Görev Yöneticisi açıldı; donmuş ekran sürecini sonlandırmak 94 ms'de, donmuş helper'ı sonlandırmak 79 ms'de pencereyi kaldırdı; `EndTask` kaldırdı. **Hayalet pencere oluşmadı** ([NOTE-014](solutions.md)).
  - **`windows-p1e6b1` (ön kapı → tam boyut): [51293607436](https://github.com/mehmetakarim/Kindora/actions/runs/51293607436) PASS** (dal `wp-e6b1`). Önceki deneme [51292230308](https://github.com/mehmetakarim/Kindora/actions/runs/51292230308) FAIL — betik kusuru (bayrak alt komuttan önce veriliyordu; ürün değil); o denemede ön kapı ve gerçek pencere testleri geçmişti.
    - Kaynak denetimi: kanca, girdi engelleme, `TOPMOST`, oturum kilidi çağrısı yok.
    - Gerçek pencere testleri (`surface_window.rs`, 9 test): tam boyutlu pencere 1024 × 728 çalışma alanını tam kapladı, `TOPMOST` değil, odak almadı, kapatıldı ve yeniden açılmadı; yedi güvenilmeyen durumun her birinde 994–1 015 ms'de kalktı; bayraksız varsayılan 520 × 300.

    | # | Test | Sonuç (tam boyutlu pencere) |
    |---|---|---|
    | 1 | Bayraksız başlangıçta pencere oluşmaz | PASS — agent `RESTRICTED` iken 8 sn pencere ve ekran süreci yok |
    | 2 | Normal boyutlu eski mod korunur | PASS — 520 × 300, `size=normal` |
    | 3 | Tam boyut yalnız açık DEV bayrağıyla | PASS — bayrak tek başına ve `bridge` ile çıkış 2; elle başlatılan `surface` çıkış 23, pencere yok |
    | 4 | Birincil monitörün çalışma alanını kaplar | PASS — pencere 0,0 1024 × 728 = çalışma alanı (tek monitör) |
    | 5 | `TOPMOST` değil | PASS — `exStyle=0x8040100` (yalnız `NOACTIVATE` + `APPWINDOW` + kenar) ; ön plan değişmedi |
    | 6 | Başka pencereye geçiş | PASS (API ile) — Not Defteri üstte ve ön planda; benzetilmiş tuşlar ona ulaştı. Fiziksel Alt+Tab **NOT RUN** |
    | 7 | Normal yöntemle kapatılır | PASS — 6 ms, çıkış kodu 20 |
    | 8 | Aynı kısıtlama için yeniden açılmaz | PASS — 8 sn; agent `RESTRICTED` kaldı |
    | 9 | Agent `FREE` deyince kalkar | PASS — son tarihten 1 771 ms sonra |
    | 10 | DEV `release` | PASS — 5 142 ms (agent yoklaması 5 sn); 8 sn yeniden açılmadı |
    | 11 | DEV dosyası silinince | PASS — 5 914 ms |
    | 12 | Agent durunca | PASS — `AGENT_STOP`'tan 951 ms sonra |
    | 13 | Agent yeniden başlayınca eski durum kullanılmaz | PASS — `epoch_changed`; 8 sn pencere yok |
    | 14 | UI gerçekten donarsa dış watchdog | PASS — 3 316 ms (`ui_stalled`); 1 568 ms sonra yeniden tam boyut |
    | 15 | Ekran süreci tamamen donarsa gözetmen | PASS — 2 789 ms (`heartbeat_lost`) |
    | 16 | Gözetmen sonlanırsa Job Object | PASS — 31 ms |
    | 17 | Gözetmen donarsa ekran süreci çıkar | PASS — 5 052 ms; sürdürülünce 2 172 ms'de yeniden |
    | 18 | İkisi birlikte donmuş: elle kurtarma | **Değerlendirildi** — pencere kalır (beklenen); başka pencere üste geldi, Görev Yöneticisi açıldı, süreçlerden birini sonlandırmak 63–78 ms'de kaldırdı; hayalet pencere yok. Bir kişinin yaptığı kurtarma **NOT RUN** |
    | 19 | Ekran süreci ölürken kullanım süresi | PASS — +12 sn / 12 sn; aynı raporlayıcı kirası |
    | 20 | Kaydedilmemiş iş, girdi | PASS (benzetimle) — Not Defteri 10 ekran süreci, 2 watchdog öldürmesi, çökme, agent yeniden başlatma ve helper öldürmesi boyunca yaşadı; metni değişmedi; kaynakta kanca / girdi engelleme yok. Gerçek kişi ve gerçek belge **NOT RUN** |

  - **Dayanıklılık (tam boyutlu pencere) — üç bağımsız 60 dakikalık çalıştırma** (dal `wp-e6b1`, `0a9e0b0`; ürün kodu ana dala gönderilenle aynı; her biri 12 uygulama/kaldırma döngüsü; ayrı runner'larda):

    | Ölçüm | [51296013026](https://github.com/mehmetakarim/Kindora/actions/runs/51296013026) | [51296029545](https://github.com/mehmetakarim/Kindora/actions/runs/51296029545) | [51296044399](https://github.com/mehmetakarim/Kindora/actions/runs/51296044399) |
    |---|---|---|---|
    | Sonuç | PASS | PASS | PASS |
    | Süre | 3728 sn | 3719 sn | 3741 sn |
    | Ekran süreci / kısıtlama; tam boyutla gösterim | 12 / 12; 12 | 12 / 12; 12 | 12 / 12; 12 |
    | Enjekte edilmemiş watchdog sonlandırması (dış / süreç içi) | 0 / 0 | 0 / 0 | 0 / 0 |
    | Ekranın kaybolup yeniden görünmesi; örneklerde beklenmeyen durum; yanlış boyut | 0; 0; 0 | 0; 0; 0 | 0; 0; 0 |
    | Helper → agent bağlantısı; kopma; protokol hatası | 2; 0; 0 | 2; 0; 0 | 2; 0; 0 |
    | UI adımı; aralık ≤ 250 / ≤ 500 / > 500 ms | 14 418; 14 388 / 18 / 0 | 14 358; 14 314 / 32 / 0 | 14 471; 14 433 / 26 / 0 |
    | En uzun adım aralığı; en uzun tek adım | 302 ms; 142 µs | 426 ms; 132 µs | 386 ms; 264 µs |
    | En yüksek UI yaşı (eşik 3000 ms) | 287 ms | 286 ms | 267 ms |
    | Kalp atışı: alınan; en uzun aralık; 1 sn'yi aşan | 5898; 503 ms; 0 | 5875; 508 ms; 0 | 5917; 504 ms; 0 |
    | Açılma gecikmesi (en az / ortanca / en çok) | 283 / 802 / 1222 ms | 356 / 799 / 1314 ms | 723 / 850 / 1229 ms |
    | Kullanım süresi (etkin / toplam / duvar saati) | 3725 / 3727 / 3728 sn | 3714 / 3718 / 3719 sn | 3736 / 3740 / 3741 sn |
    | CPU (agent / helper) | 0,53 / 1,59 sn | 0,55 / 1,86 sn | 0,70 / 2,06 sn |
    | Agent özel bellek (temel → son; en yüksek) | 2396 → 2608; 2744 KB | 2376 → 2456; 2752 KB | 2532 → 2468; 2684 KB |
    | Helper özel bellek (temel → son; en yüksek) | 1460 → 1456; 1500 KB | 1456 → 1428; 1480 KB | 1504 → 1452; 1524 KB |
    | Tanıtıcı (agent; helper) | 174 → 172; 163 → 158 | 174 → 172; 163 → 158 | 174 → 172; 163 → 158 |
    | Temizlik | temiz | temiz | temiz |

    - Kabul koşulu (enjekte edilmemiş watchdog sonlandırması 0, açıklanamayan ekran titremesi 0): **üçünde de karşılandı**. Başarısız veya yeniden çalıştırılan dayanıklılık çalıştırması yok.
    - Kısa deneme (4 dk, tam boyut): [51295999900](https://github.com/mehmetakarim/Kindora/actions/runs/51295999900) PASS.
    - Ölçülmeyen: ekran sürecinin kendi CPU / bellek / GDI nesnesi tüketimi (süreç her kısıtlamada yeniden başlar; betik agent ve helper'ı örnekler).
  - **Regresyon (Windows CI), dal `wp-e6b1` `0a9e0b0` (ana dala gönderilen ağaçla aynı; yalnız geçici iş akışı tetikleyicisi farklı): 15 / 15 PASS** — [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51296051225), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51296057075), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51296062427), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/51296068726), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51296075666), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51296081218), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51296087114), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51296093301), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51296099004), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51296103998), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51296109686), [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51296116869), [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51296123847), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51296129661), [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51293607436). Yürütülen ve tamamlanan: 15; iptal edilen veya atlanan: 0.
  - **`main` `d93cada` (E.6B.1, 2026-12-23): 15 / 15 PASS** — [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/51309177217), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/51309177737), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/51309177237), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/51309178314), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/51309177231), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/51309177467), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/51309177532), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/51309177325), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/51309177377), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/51309177334), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/51309177774), [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/51309177352), [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/51309177422), [p1e6b1](https://github.com/mehmetakarim/Kindora/actions/runs/51309177435), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/51309177606). `windows-p1e6b1` ana dalda ön kapıyı ve tam boyut senaryolarını yeniden koştu. Dayanıklılık çalıştırmaları doğrulama dalında yapıldı (yukarıda).
  - **Kabul kararları (ADR-0016 §23.7):**
    - **Teknik CI kabulü: PASS** — izole Windows CI (GitHub `windows-2022`, tek monitör, çalışma alanı 1024 × 728, varsayılan ölçek): 20 zorunlu testin 17'si ölçümle PASS; 6, 18 ve 20'nin bir kişi / fiziksel girdi gerektiren kısımları NOT RUN (API ve benzetimle ölçülen kısımları PASS); üç dayanıklılık çalıştırması PASS; regresyon 15 / 15 PASS.
    - **Gerçek konsol kurtarma kabulü: NOT RUN** — gerçek cihaz kurulumu ayrı onay ister; istenmedi, yapılmadı.
    - **E.6B.1 nihai durumu: tamamlanmadı** (ikinci kabul bekliyor). CI kabulü Lenovo kabulü değildir.
    - **Lenovo DEV kabulü (2026-12-23): Gate L0 tamamlanmadı** — gerçek Lenovo envanteri bekleniyor. Plan, onay noktaları, betik karmaları ve L0–L3 sonuç tabloları: [docs/plans/p1e6b1-lenovo-kabul.md](plans/p1e6b1-lenovo-kabul.md). Araçlar (`packaging/p1e6b1-lenovo/`: envanter, yedek, DEV hazırlığı, geri yükleme) o tarihte yalnız geçici `wp-lenovo-l0` dalındaydı; 2026-12-24'te `main`'e alındı (operatör bildirimi: plan §2A). Sentetik Windows CI (`windows-lenovo-l0`): [51365687029](https://github.com/mehmetakarim/Kindora/actions/runs/51365687029) **FAIL** (20 / 22; bir test kusuru, bir gerçek kusur — NOTE-012), düzeltmeyle [51366711100](https://github.com/mehmetakarim/Kindora/actions/runs/51366711100) **PASS** (22 PASS, 2 NOT RUN: yükseltilmemiş kabuk; görev + helper varken envanter). Lenovo envanteri (operatör raporu): Windows 11 Pro 26H2, servis / süreç / kurulum klasörü **yok**, veritabanı şema v1 (WAL). O-2 onaylandı ama ilk yedek denemesini betik reddetti (servis bulunamadı; hiçbir şey değişmedi); betik servissiz soğuk yedek için uyarlandı: [51374147689](https://github.com/mehmetakarim/Kindora/actions/runs/51374147689) **PASS** (27 PASS, 2 NOT RUN). Sentetik CI Lenovo kabulü değildir: Lenovo'da Y-1 yedeği, L1, L2, L3 ve oturum testleri **NOT RUN**.
  - **NOT RUN (PASS sayılmaz):**
    - Gerçek konsol kurtarma kabulü: Ctrl+Alt+Del ve güvenli masaüstü; fiziksel klavyeyle Alt+Tab; Görev Yöneticisi'nin bir kişi tarafından kullanılması; oturum kapatma / kullanıcı değiştirme / kilit / uyku; birlikte donmada bir kişinin kurtarması; kapatma düğmesine fareyle tıklama.
    - Lenovo; standart (yükseltilmemiş) hesap; Zamanlanmış Görev ile başlatılan helper'da tam boyut.
    - Çoklu monitör, %125 / %150 ölçek, monitör tak/çıkar, otomatik gizlenen görev çubuğu, tam ekran uygulamalar — E.6B.2.
    - `TOPMOST` — E.6B.3 (başlamadı).
- **Doğrulama sonucu (E.6B.0B, 2026-12-09)** — E.6B.0 ve E.6B.0A sonuçlarından ayrıdır:
  - **Başlangıç:** `main` `4612622` 13 / 13 PASS. Tarihsel dayanıklılık: 1 FAIL (OBS-016), 2 PASS (aşağıdaki E.6B.0A bloğu); bu sonuçlar değişmedi.
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, Windows hedefli clippy (`windows-session`, `ipc-protocol`), `cargo test --workspace` PASS (245 test). Gerçek pencere, süreç ve Job Object testleri macOS'ta çalışmaz.
  - **Gerçek pencere testleri (Windows CI, `surface_window.rs`, 7 test PASS):**
    - Yanlış pozitif — `a_stalled_diagnostics_thread_does_not_stall_the_ui`: tanılama iş parçacığı 5 sn takılı ve UI takılma dosyası diskte; en yüksek UI yaşı 205 ms, ileti döngüsü yanıtı ≈ 0,1 ms, aynı pencere, adım aralığı en çok 208 ms.
    - Gerçek pozitif — `a_really_stalled_ui_loop_is_reported_as_stalled`: UI yaşı 3 sn eşiğini 3 177 ms'de aştı; işletim sistemi pencereyi yanıtsız gördü (`SendMessageTimeout`).
    - `a_healthy_ui_loop_keeps_ticking_without_gaps`: 3 sn'de 15 adım, en uzun aralık 208 ms.
  - **`windows-p1e6b0b` — gerçek LocalService agent'ıyla on senaryo: [48314712502](https://github.com/mehmetakarim/Kindora/actions/runs/48314712502) PASS** (dal `wp-e6b0b`). Önceki üç deneme FAIL — hepsi betik kusuru, ürün değil: [48311258727](https://github.com/mehmetakarim/Kindora/actions/runs/48311258727) ve [48312612672](https://github.com/mehmetakarim/Kindora/actions/runs/48312612672) (benzetilmiş girdi yoktu; kullanım süresi beklemede kaldı), [48313404804](https://github.com/mehmetakarim/Kindora/actions/runs/48313404804) (betik değişkeni ortak sayacı ezdi). Bu denemelerde de 1–3. senaryolar geçmişti.

    | # | Senaryo | Pencerenin kalkması | Kullanım süresi (ölçülen / duvar saati) | Sonuç |
    |---|---|---|---|---|
    | 1 | DEV dosya erişimi 5 sn gecikti (UI sağlıklı) | **kalkmadı**; öldürme 0; ileti yanıtı ≤ 1 ms | +6 / 5 sn | PASS |
    | 3 | UI hızlı; tanılama iş parçacığı 20 sn donmuş, takılma dosyası 12 sn diskte | **kalkmadı**; öldürme 0; kalp atışı aralığı en çok 500 ms; UI yaşı en çok 201 ms; adım aralığı en çok 230 ms | +44 / 44 sn | PASS |
    | 2 | UI ileti döngüsü gerçekten 4 sn takıldı | 3 186 ms (`ui_stalled`, bildirilen UI yaşı 3 016 ms); yeni süreç 1 331 ms sonra | +6 / 5 sn | PASS |
    | 4 | Ekran sürecinin bütün iş parçacıkları donmuş | 2 838 ms (`heartbeat_lost`) | +6 / 5 sn | PASS |
    | 9 | Ekran süreci çöktü | < 20 ms; yeni süreç 2 200 ms sonra | +2 / 2 sn | PASS |
    | 10 | Kısıtlama kaldırıldı | 4 969 ms; 12 sn yeniden açılmadı | +16 / 17 sn | PASS |
    | 8 | Ekran süreci normal çıktı (kullanıcı kapattı, kod 20) | < 20 ms; 8 sn yeniden açılmadı | +8 / 8 sn | PASS |
    | 7 | Agent durdu, sonra yeniden başladı | 982 ms; yeniden başlayınca 8 sn açılmadı | +8 / 16 sn (agent kapalıyken ölçüm yok; beklenen) | PASS |
    | 5 | `activity` helper'ı donmuş | 5 030 ms (ekran süreci kendisi çıktı); helper sürdürülünce 2 250 ms'de yeniden | +12 / 12 sn | PASS |
    | 6 | `activity` helper'ı sonlandırıldı | 47 ms (Job Object); yeni helper 251 ms'de gösterdi ve raporlamayı aldı | +8 / 7 sn | PASS |

    - 1–4, 8–10. senaryolarda helper tek raporlayıcı kaldı (aynı kira) ve ölçülen süre duvar saatiyle ± 5 sn içinde eşleşti (benzetilmiş girdiyle). 5–7. senaryolarda eşleşme beklenmez; değerler yalnız kaydedildi.
  - **Dayanıklılık — üç bağımsız 60 dakikalık çalıştırma** (dal `wp-e6b0b`, `4a37093`; ürün kodu ana dala gönderilenle aynı; her biri 12 kısıtlama: 240 sn kısıtlı + 60 sn serbest; ayrı runner'larda aynı anda):

    | Ölçüm | [48314714944](https://github.com/mehmetakarim/Kindora/actions/runs/48314714944) | [48314729500](https://github.com/mehmetakarim/Kindora/actions/runs/48314729500) | [48314745101](https://github.com/mehmetakarim/Kindora/actions/runs/48314745101) |
    |---|---|---|---|
    | Sonuç | PASS | PASS | PASS |
    | Süre | 3719 sn | 3700 sn | 3726 sn |
    | Ekran süreci / kısıtlama | 12 / 12 | 12 / 12 | 12 / 12 |
    | Watchdog öldürmesi (dış / süreç içi) | 0 / 0 | 0 / 0 | 0 / 0 |
    | Gereksiz pencere yeniden oluşturma; örneklerde beklenmeyen durum | 0; 0 | 0; 0 | 0; 0 |
    | UI adımı sayısı | 14 352 | 14 319 | 14 382 |
    | Adımlar arası süre ≤ 250 / ≤ 500 / ≤ 1000 / ≤ 3000 / > 3000 ms | 14 319 / 21 / 0 / 0 / 0 | 14 288 / 19 / 0 / 0 / 0 | 14 352 / 18 / 0 / 0 / 0 |
    | En uzun adım aralığı; en uzun tek adım | 435 ms; 120 µs | 400 ms; 135 µs | 348 ms; 88 µs |
    | 1 sn'yi aşan UI boşluğu | 0 | 0 | 0 |
    | Kalp atışı: alınan; en uzun aralık; 1 sn'yi aşan | 5879; 503 ms; 0 | 5873; 501 ms; 0 | 5888; 502 ms; 0 |
    | Pencere görünürken en yüksek UI yaşı (eşik 3000 ms) | 274 ms | 297 ms | 243 ms |
    | Helper → agent bağlantısı; kopma | 2; 0 | 2; 0 | 2; 0 |
    | `MessageTooLarge` / `TooManyErrors`; protokol hatası | 0; 0 | 0; 0 | 0; 0 |
    | Açılma gecikmesi (en az / ortanca / en çok) | 315 / 766 / 1142 ms | 283 / 816 / 1282 ms | 469 / 995 / 1294 ms |
    | Kullanım süresi (etkin / toplam / duvar saati) | 3715 / 3717 / 3719 sn | 3695 / 3698 / 3700 sn | 3721 / 3725 / 3726 sn |
    | CPU (agent / helper) | 0,36 sn / 1,05 sn | 0,42 sn / 0,83 sn | 0,28 sn / 0,36 sn |
    | Agent özel bellek (temel → son; en yüksek) | 2416 → 2692; 2752 KB | 2448 → 2764; 2812 KB | 2500 → 2512; 2752 KB |
    | Helper özel bellek (temel → son; en yüksek) | 1520 → 1436; 1520 KB | 1548 → 1472; 1548 KB | 1488 → 1444; 1492 KB |
    | Tanıtıcı (agent; helper) | 174 → 172; 159 → 154 | 174 → 172; 159 → 154 | 174 → 172; 159 → 154 |
    | İş parçacığı (agent; helper) | 10 → 7; 7 → 4 | 9 → 7; 7 → 4 | 10 → 7; 6 → 4 |
    | Temizlik | temiz | temiz | temiz |

    - Kabul koşulu (enjekte edilmemiş watchdog sonlandırması 0, gereksiz pencere yeniden oluşturma 0): **üçünde de karşılandı**.
    - **Tarihsel sonuçlarla birlikte:** düzeltmeden önce 3 çalıştırma (1 FAIL — OBS-016, 2 PASS; E.6B.0A bloğu); düzeltmeden sonra 3 çalıştırma (3 PASS). Toplam 72 kısıtlamada 1 olay; olay düzeltmeden önceydi. **Üç PASS tarihsel kök nedeni kanıtlamaz** (düzeltmeden önce de art arda iki temiz çalıştırma vardı); bilinen bloklayıcı işlemin kaldırılması ve deterministik testlerle birlikte sağlamlaştırmanın kabulünü destekler.
    - Kısa deneme (4 dk): [48311257864](https://github.com/mehmetakarim/Kindora/actions/runs/48311257864) PASS.
  - **Regresyon (Windows CI), dal `wp-e6b0b` `1af4be7` (ana dala gönderilen ağaçla aynı; yalnız geçici iş akışı tetikleyicisi farklı): 14 / 14 PASS** — [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48316193250), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48316200594), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48316207669), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48316214455), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48316221505), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48316229206), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48316236535), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48316243063), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48316248004), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48316254400), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/48316262008), [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/48316270230), [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/48316191213), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48316276083).
  - **`main` `423c57b` (E.6B.0B, 2026-12-09): 14 / 14 PASS** — [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48327570442), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48327570240), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48327570245), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48327570374), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48327570296), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48327570285), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48327570293), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48327570294), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48327570303), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48327570263), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/48327570362), [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/48327570328), [p1e6b0b](https://github.com/mehmetakarim/Kindora/actions/runs/48327570784), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48327570273). Dayanıklılık çalıştırmaları ayrıdır (yukarıda, doğrulama dalında).
  - **NOT RUN:**
    - Lenovo; standart (yükseltilmemiş) hesap.
    - OBS-016 olayının yeniden üretimi (olay tektir; nedeni enjekte edilemedi çünkü bilinmiyor).
    - Kayıt dosyası yazımının UI iş parçacığında bloke olması (kalan risk, ADR-0016 §22.5) — enjekte edilmedi.
    - Birlikte donma (yalnız karar); hayalet pencere; uyku / kilit / kullanıcı değiştirme sırasında dayanıklılık; 60 dakikadan uzun tek çalıştırma.
    - Tam boyutlu pencere, `TOPMOST`, çoklu monitör — E.6B.1+ (başlamadı).
- **Doğrulama sonucu (E.6B.0A, 2026-12-09)** — E.6B.0 sonuçlarından ayrıdır:
  - **`main` `0f5ce3e` (yalnız belge değişikliği): 11 PASS, 1 FAIL.** FAIL: [windows-p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48116610653) — test kusuru, [BUG-014](solutions.md). `f77dd32` sonucu (12/12 PASS) bundan bağımsızdır ve değişmedi.
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, Windows hedefli clippy (`windows-session`, `ipc-protocol`), `cargo test --workspace` PASS.
    - Yeni: kimlik kararı 6 test (`server_identity`), doğrulanamayan sunucuya bayt gönderilmediği 1 test (`surface_model`), BUG-014 yeniden üretimi 1 test, OBS-015 sınırı 1 test.
  - **İş Paketi A — `windows-p1e5a`:** kök neden ve kanıt [BUG-014](solutions.md). Düzeltmeyle [48258914424](https://github.com/mehmetakarim/Kindora/actions/runs/48258914424) (`a275e42`) PASS. Tekrar çalıştırmanın geçmesi kanıt sayılmadı; kanıt, eski testin geciktirilmiş motor başlangıcıyla yerelde aynı biçimde düşmesidir.
  - **İş Paketi B — `windows-p1e6b0a`** (gerçek LocalService servisi; `ci/p1e6b0a-agent-identity.ps1`): [48260426341](https://github.com/mehmetakarim/Kindora/actions/runs/48260426341) (`05a148f`), [48261947186](https://github.com/mehmetakarim/Kindora/actions/runs/48261947186) (`829a0bf`), [48262938156](https://github.com/mehmetakarim/Kindora/actions/runs/48262938156) (`01046d1`) PASS.

    | # | Senaryo | Sonuç |
    |---|---|---|
    | I1 | Gerçek LocalService servisi | Doğrulandı (`agent_server_verified`), pencere açıldı; ekran süreci de kendisi doğruladı |
    | I2 | Agent yeniden başladı | Yeni PID yeniden doğrulandı; eski doğrulama kullanılmadı |
    | I3 | Servis klasörü dışındaki helper | Ret `service_binary_mismatch`; agent `RESTRICTED` iken pencere yok |
    | I4 | Aynı kullanıcının sahte agent'ı (agent durmuş) | Ret `owner_not_local_service` (sahip `S-1-5-32-544`); 20 sn pencere ve ekran süreci yok; sahte sunucuya gözetmenden **0** sorgu |
    | I5 | Sahte süreç adı tutarken gerçek agent | Agent başlamadı (`Access is denied`); pencere yok |
    | I6 | **LocalService olarak** çalışan sahte agent (servis değil) | Sahip `S-1-5-19` (1. katmanı geçer); ret `service_not_running`; 20 sn pencere yok; 0 sorgu |
    | I7 | Gerçek agent geri geldi | Yeniden doğrulandı, pencere açıldı |
    | I8 | Yayımlanmış P1D agent'ı servis olarak | Doğrulandı, `UNSUPPORTED`, pencere yok |

    - Kontrol: her sahte agent, doğrulama yapmayan tanılama sorgusuna (`kindora-helper restriction`) `RESTRICTED` yanıtı verdi — doğrulama olmasaydı ekran açılırdı.
    - Yalnız birim testiyle sınananlar: sunucu PID'i ≠ servis PID'i, servis hesabı/türü uyuşmazlığı, sahibin okunamaması.
  - **Regresyon (Windows CI), doğrulama dalı `wp-e6b0a`:**
    - `829a0bf`: [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48262015513), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48262021059), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48262027661), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48262033492), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48262039840), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48262045865), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48262050512), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48262057591), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48262070620), [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/48261947186) PASS.
    - `05a148f` (ürün kodu aynı): [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48260474958), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/48260481172) PASS. `p1e6b0` 14. senaryo güncellendi: kullanıcının konsol sürecinde çalışan eski agent artık `owner_not_local_service` ile reddedilir (ekran yine yok); eski agent'ın servis olarak `UNSUPPORTED` yolu I8'de.
    - **[p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48262063159) FAIL** — bu aşamayla ilgisiz: süre vaktinde bitti, neden etiketi `hard_deadline` oldu ([OBS-015](solutions.md)). Test beklentisi daraltılarak düzeltildi; `b18c8e9`'da [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48265026448) ve [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48265032707) PASS.
    - **Son seri (ana dala gönderilen kodla aynı ağaç), dal `wp-e6b0a-final` `8e723bf`: 12 / 12 PASS** — [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48285249509), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48285255972), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48285262192), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48285267787), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48285274342), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48285280981), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48285288965), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48285297005), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48285302385), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48285310373), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/48285315847), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48285322094). Aynı ürün koduyla (`bd9d9af`, yalnız iş akışı tetikleyicileri farklı): [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/48274121276) PASS ve 60 dakikalık ikinci dayanıklılık çalıştırması PASS. Tanılama eklenmeden önceki seri `8272042`'de de 12 / 12 PASS idi.
    - Önceki tur: [48260426298](https://github.com/mehmetakarim/Kindora/actions/runs/48260426298) (dayanıklılık betiği kusuru: raporlayıcı agent'ta yayımlanmadan sorgulandı; ürünle ilgisiz).
  - **Dayanıklılık — `windows-p1e6b0a-soak`** (her biri ≈ 62 dk; 12 kısıtlama: 240 sn kısıtlı + 60 sn serbest; 30 sn'de bir örnek; normal boyutlu tanılama penceresi):

    | Ölçüm | 1. çalıştırma [48262938232](https://github.com/mehmetakarim/Kindora/actions/runs/48262938232) (`01046d1`) — **FAIL** | 2. çalıştırma [48274121272](https://github.com/mehmetakarim/Kindora/actions/runs/48274121272) (`bd9d9af`, tanılamalı) — PASS |
    |---|---|---|
    | Helper → agent bağlantısı | 2 (raporlayıcı + gözetmen); kopma yok | 2; kopma yok |
    | Agent bağlantısı (toplam; kalanı betiğin tek seferlik sorguları) | 117 | 116 |
    | `MessageTooLarge` / protokol hatası | betik durduğu için değerlendirilmedi | 0 |
    | Ekran süreci / kısıtlama | **13 / 12** | 12 / 12 |
    | Dış watchdog öldürmesi | **1 (`ui_stalled`)** — yanlış pozitif mi gerçek takılma mı bilinmiyor ([OBS-016](solutions.md)) | 0 |
    | 1 sn'yi aşan UI gecikmesi (`surface_ui_gap`) | ölçülmüyordu | 0 |
    | Örneklerde beklenmeyen pencere durumu | 0 | 0 |
    | Açılma gecikmesi (en az / ortanca / en çok) | 359 / ≈ 630–780 / 1078 ms | 303 / 992 / 1322 ms |
    | Kullanım süresi (etkin / toplam / duvar saati) | 3722 / 3726 / 3727 sn | 3725 / 3729 / 3730 sn |
    | CPU (agent / helper) | 0,36 sn / 0,22 sn | 0,50 sn (%0,013) / 1,48 sn (%0,04) |
    | Agent özel bellek (başlangıç → son; en yüksek) | 2224 → 2524 KB; 2764 KB | 2364 → 2400 KB; 2676 KB |
    | Helper özel bellek (başlangıç → son; en yüksek) | 1456 → 1456 KB; 1540 KB | 1492 → 1452 KB; 1496 KB |
    | Tanıtıcı (agent / helper) | 171 → 172 / 149 → 154 | 174 → 172 / 159 → 154 |
    | İş parçacığı (agent / helper) | 8 → 7 / 7 → 4 | 9 → 7 / 6 → 4 |
    | Temizlik (servis, klasör, pencere, süreç) | temiz | temiz |

    - 1. çalıştırmada betik ilk düşen denetimde durdu; kalan denetimler **değerlendirilmedi** (PASS sayılmaz). Betik artık bütün denetimleri ve ölçümleri yazar.
    - 2. çalıştırmanın geçmesi 1. çalıştırmadaki öldürmenin nedenini **açıklamaz**: 24 kısıtlamada 1 olay; kök neden bilinmiyor.
    - İki çalıştırma arasındaki helper CPU farkı (0,22 → 1,48 sn) açıklanmadı; ikisi de eşiğin (%2) çok altında.
    - **3. çalıştırma, `main` `3d88b2f`: [48289538776](https://github.com/mehmetakarim/Kindora/actions/runs/48289538776) PASS** (3720 sn): 12 süreç / 12 kısıtlama, watchdog öldürmesi 0, 1 sn'yi aşan UI boşluğu 0, helper bağlantısı 2, protokol hatası 0; açılma 811 / 1128 / 1253 ms; kullanım etkin 3715 / toplam 3719 sn; CPU agent 0,64 sn, helper 1,18 sn; agent 2396 → 2480 KB (en yüksek 2764), helper 1484 → 1444 KB (en yüksek 1492); temizlik temiz. OBS-016 yine tekrarlanmadı (toplam 36 kısıtlamada 1 olay); kök neden hâlâ bilinmiyor.
    - Kısa çalıştırmalar (4 dk): [48261947179](https://github.com/mehmetakarim/Kindora/actions/runs/48261947179) PASS.
  - **`main` `3d88b2f` (E.6B.0A, 2026-12-09): 13 / 13 PASS** — [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48289539073), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48289539275), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48289539049), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48289539416), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48289538758), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48289539200), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48289538976), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48289539011), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48289538969), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48289539294), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/48289539116), [p1e6b0a](https://github.com/mehmetakarim/Kindora/actions/runs/48289539033), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48289539110). Dayanıklılık çalıştırması ayrıdır (yukarıda).
  - **NOT RUN:**
    - Lenovo; standart (yükseltilmemiş) hesapta kimlik doğrulaması (SCM sorgusu ve boru sahibinin okunması) — CI helper'ı yükseltilmiş çalışır.
    - Gerçek servis çalışırken borunun başka bir LocalService sürecince tutulması (agent adı alamazsa durur; PID uyuşmazlığı yalnız birim testinde).
    - Yönetici yetkili saldırgan (sağlanmayan garanti).
    - Birlikte donma (yalnız karar belgesi); hayalet pencere davranışı.
    - 60 dakikadan uzun çalıştırma; uyku/kilit/kullanıcı değiştirme sırasında dayanıklılık.
    - Tam boyutlu pencere, `TOPMOST`, çoklu monitör — E.6B.1+ (başlamadı).
- **Doğrulama sonucu (E.6B.0 ve OBS-014, 2026-12-08):**
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, Windows hedefli clippy (`windows-session`, `ipc-protocol`), `cargo test --workspace` PASS (235 test; 18'i yeni). Gerçek süreç, pencere, Job Object ve taşıma yarışı testleri macOS'ta çalışmaz.
  - **OBS-014 (ayrı iş paketi):**
    - Taşıma yarışı yeniden üretildi ve doğal bir olay yakalandı: [48080236741](https://github.com/mehmetakarim/Kindora/actions/runs/48080236741) (dal `wp-obs014`; ham boruda baytların ≈ %14'ü kayıp; 420 tekrarda 1 başarısızlık, `outcome=MessageTooLarge`).
    - Düzeltmeyle: [48080907144](https://github.com/mehmetakarim/Kindora/actions/runs/48080907144) (dal `wp-obs014-fix`; kayıp 0; 5 000 / 5 000 istek; 420 / 420 tekrar).
    - Kontrollü durumlar (`screen_time_e2e.rs`): agent kapatması → `TooManyErrors` (≈ 16,3 sn); helper zaman aşımı → `response timeout`; ikisi de doğru sınıflandırıldı (12 çalıştırmada 12).
    - Ayrıntı ve sınırlar: [docs/solutions.md](solutions.md) OBS-014.
  - **E.6B.0 senaryo eşlemesi** (`K` = `windows-session/tests/surface_supervisor.rs` karar mantığı ve denetim kanalı, `S` = aynı dosyada sahte ekran süreciyle süreç işlemleri (yalnız Unix), `W` = `ci/p1e6b0-surface-process.ps1` gerçek LocalService agent'ı + gerçek helper + gerçek ayrı süreç (Windows CI)):

    | # | Senaryo | Test | Sonuç |
    |---|---|---|---|
    | 1 | `activity` çalışırken ayrı ekran süreci başlar | S, W (üst süreç = helper; pencere sahibi ≠ helper; aynı oturum, oturum 0 değil) | PASS |
    | 2 | Başlangıçta `RESTRICTED` yoksa ekran oluşturulmaz | K, S, W (5 sn: süreç yok, pencere yok) | PASS |
    | 3 | Geçerli kısıtlamada ekran görünür | W (693–1 140 ms; 520×300, en üstte değil, odak almadı) | PASS |
    | 4 | Kısıtlama kalkınca ekran süreci kapanır | W (çıkış kodu 0) | PASS |
    | 5 | Ekran UI iş parçacığı donarsa dış watchdog kaldırır | K, W (3 280–3 341 ms, `ui_stalled`) | PASS |
    | 6 | Ekran sürecinin tamamı askıya alınırsa dış watchdog sonlandırır | K, S, W (`NtSuspendProcess`; 2 803–2 848 ms, `heartbeat_lost`) | PASS |
    | 7 | Ekran çökerse `activity` çalışmaya devam eder | S, W | PASS |
    | 8 | Ekran sonlandırıldığında kullanım süresi artmaya devam eder | W (benzetilmiş girdiyle etkin süre 0 → 26 sn / 28 sn; kiralama hiç kaybolmadı) | PASS |
    | 9 | `activity` sonlanır/donarsa ekran yetim kalmaz | W (öldürüldü + ekran askıda → 31–32 ms, Job Object; donduruldu → 4 769–4 839 ms, ekran kendisi çıktı) | PASS |
    | 10 | Agent durduğunda ekran ≤ 10 sn'de kalkar | K, S, W (762–991 ms) | PASS |
    | 11 | Agent yeniden başlayınca eski kanıt kullanılmaz | K, W (8 sn: süreç yok, pencere yok) | PASS |
    | 12 | İkinci ekran başlatma girişimi reddedilir | W (çıkış kodu 24; ikinci `activity` hemen çıkar) | PASS |
    | 13 | Yetkisiz kontrol kanalı girişimi reddedilir | K (sahte/yeniden oynatılmış kalp atışı; "göster" satırı yok), S, W (biçimi doğru el sıkışma verilen yetkisiz süreç: çıkış kodu 23, pencere yok) | PASS |
    | 14 | Eski agent / yeni helper uyumluluğu | W (yayımlanmış P1D agent'ı: `UNSUPPORTED`, ekran süreci yok, raporlama çalışıyor) | PASS |
    | 15 | Tek raporlayıcı ilkesi bozulmaz | W (kiralama ve rakip rapor sayısı değişmedi; ekran süreci tek salt okunur bağlantı) | PASS |
    | 16 | Helper yeniden başlatma ve zamanlanmış görev davranışı | W (konsol kapanışı → temiz çıkış, iz dosyası silindi; yeni helper ekranı geri getirdi), zamanlanmış görev: `windows-p1d` regresyonu | PASS |
    | 17 | Bellek, CPU ve süreç sayısı | W (120 sn + 4 döngü ≈ 4 dk örnek; saatlerce çalıştırma **NOT RUN**) | PASS |
    | 18 | Test başarısız olduğunda bütün süreçler temizlenir | W (`-InjectFailure`: helper, ekran süreci ve pencere canlıyken bilerek başarısızlık → hiçbir şey kalmadı) | PASS |
    | — | Yeniden başlatma fırtınası yok | K (10 dk benzetim), S | PASS |
    | — | Kullanıcı kapatır; aynı kısıtlama için yeniden açılmaz; agent değişmez | K, S, W (çıkış kodu 20) | PASS |

  - **Windows CI `windows-p1e6b0`** (doğrulama dalı `wp-e6b0`): [48088392286](https://github.com/mehmetakarim/Kindora/actions/runs/48088392286) (`eea29bf`) ve [48090382392](https://github.com/mehmetakarim/Kindora/actions/runs/48090382392) (`173e013`) PASS. Ölçümler: [ADR-0016 §19.9](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
    - Önceki turlar: [48084746344](https://github.com/mehmetakarim/Kindora/actions/runs/48084746344) (test dosyasında Windows clippy uyarısı), [48085132056](https://github.com/mehmetakarim/Kindora/actions/runs/48085132056) (iş akışı adımının çıkış kodu; ürün ve betik doğru çalıştı), [48087208539](https://github.com/mehmetakarim/Kindora/actions/runs/48087208539) (betik kusurları: etkin kısıtlama varken yeni istek; girdi olmadan süre artışı beklentisi).
    - **[48085786249](https://github.com/mehmetakarim/Kindora/actions/runs/48085786249) FAIL — ürün kusuru (OBS-014):** taşıma düzeltmesi olmadan, 60 sn içinde iki bağlantı `MessageTooLarge` ile koptu; ekran süreci penceresini kapatıp çıktı (fail-open doğru çalıştı), test bu yüzden düştü. Düzeltmeyle sonraki çalıştırmalarda görülmedi.
  - **`windows-p1e6a`** betiği yeni süreç modeline uyarlandı (senaryolar aynı; 16. senaryoda pencereyi artık dış watchdog kaldırıyor ve helper çalışmaya devam ediyor): [48085131895](https://github.com/mehmetakarim/Kindora/actions/runs/48085131895), [48088392100](https://github.com/mehmetakarim/Kindora/actions/runs/48088392100), [48090382258](https://github.com/mehmetakarim/Kindora/actions/runs/48090382258) PASS.
  - **Regresyon (Windows CI), doğrulama dalı `wp-e6b0`, `173e013` — on iki iş akışının hepsi PASS:** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48090393116), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48090403766), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48090414309), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48090423954), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48090435725), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48090445784), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48090455157), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48090465751), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48090474322), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48090382258), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/48090382392), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48090483027).
  - **`main`, `f77dd32` — on iki iş akışının hepsi PASS (2026-12-08):** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48112024947), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48112024986), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48112024898), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48112025049), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48112024835), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48112024859), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48112024904), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48112024841), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48112024851), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48112024974), [p1e6b0](https://github.com/mehmetakarim/Kindora/actions/runs/48112025121), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48112025036). Bu bir geliştirme/CI kabulüdür; Lenovo kabulü değildir.
  - **NOT RUN:**
    - Lenovo; gerçek konsol oturumu; Zamanlanmış Görev ile başlatılan helper'da ekran süreci (yalnız elle ve `conhost` ile başlatıldı); Windows Home; ayrı standart hesap (CI'da helper yükseltilmiş çalıştı).
    - Gözetmen ve ekran sürecinin **birlikte** donması (pencere kalır; garanti verilmez).
    - Oturum kilidi, uyku/uyanma, hızlı kullanıcı değiştirme, RDP ve UAC güvenli masaüstü sırasında ekran süreci.
    - Saatler süren çalıştırma; ölçümlerin dağılımı (değerler iki çalıştırmadandır).
    - Sahte agent (boru adını ele geçiren kullanıcı süreci) senaryosu.
    - Tam ekran, çoklu monitör, `TOPMOST`, odak ve kurtarma yolları — E.6B.1+ (başlamadı).
- **Doğrulama sonucu (E.6A, 2026-12-08):**
  - **macOS:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, Windows hedefli clippy (`windows-session` dahil), `cargo test --workspace` PASS (217 test; 10'u yeni). Gerçek pencere testleri macOS'ta çalışmaz (yalnız Windows).
  - **Senaryo eşlemesi** (`M` = `windows-session/tests/surface_model.rs` saf model, `P` = `windows-session/tests/surface_window.rs` gerçek Win32 penceresi + betikli durum kaynağı (yalnız Windows CI), `W` = `ci/p1e6a-restriction-surface.ps1` gerçek LocalService agent'ı + gerçek helper):

    | # | Senaryo | Test | Sonuç |
    |---|---|---|---|
    | 1 | Başlangıçta pencere yok | M, P, W | PASS |
    | 2 | DEV `RESTRICTED` → pencere açılır | M, P, W (399 ms) | PASS |
    | 3 | DEV `FREE` → pencere kapanır | M, P, W (DEV `release`, 560 ms) | PASS |
    | 4 | `DISABLED` → pencere yok | M, P, W | PASS |
    | 5 | `UNAVAILABLE` → fail-open | M, P | PASS |
    | 6 | `UNSUPPORTED` → pencere yok | M, P | PASS |
    | 7 | Agent durduruldu → ≤ 10 sn | M, P, W (834 ms) | PASS |
    | 8 | Agent yeniden başladı → eski durum kullanılmaz | M, P (dönem değişimi), W | PASS |
    | 9 | Anlık görüntü bayat → kapanır | M, P | PASS |
    | 10 | Bozuk IPC yanıtı → kapanır | M (7 tutarsızlık türü), P | PASS |
    | 11 | DEV dosyası kaldırıldı → kapanır | W (33 ms) | PASS |
    | 12 | Süre doldu → kapanır | M, W (797 ms) | PASS |
    | 13 | Helper olağan kapatıldı → pencere kalmaz | P (durdurma), W (konsol kapatma, 486 ms) | PASS |
    | 14 | Helper zorla sonlandırıldı → pencere kalmaz | W (< 20 ms) | PASS |
    | 15 | Aynı durumda yeniden pencere oluşturulmaz | M (59 yineleme), P, W (10 sn, `windows_created=1`) | PASS |
    | 16 | UI ileti döngüsü takıldı → ölçüm | P (karar 7,3 sn), W (pencere 7 104 ms'de kalktı; süreç çıkış kodu 86) | PASS |
    | 17 | Sorgu iş parçacığı takıldı → ölçüm | M, P (3,9 sn), W (4 059 ms; watchdog gerekmedi) | PASS |
    | 18 | P1.D arka plan ölçümü etkilenmez | W (bayraklı helper etkin raporlayıcı; bayraksız helper hiç ekran kaydı üretmedi), P1.D regresyonu | PASS |
    | — | Pencere zararsız (boyut, en üstte değil, odak almadı, kapatma düğmesi) | P, W | PASS |
    | — | Kullanıcı kapatır; aynı kısıtlama için yeniden açılmaz; agent durumu değişmez | M, P | PASS |
    | — | Bağlantı hatasında yoğun yeniden deneme yok | M (`agent_source_…`, yalnız Unix), W (1,00 sorgu/sn) | PASS |

    - 5, 6, 9 ve 10 gerçek agent'la **üretilemez**; gerçek pencere ve betikli durum kaynağıyla (P) Windows CI'da sınandı.
  - **Windows CI `windows-p1e6a`** (doğrulama dalı `wp-e6a`): [48042104185](https://github.com/mehmetakarim/Kindora/actions/runs/48042104185) (`afb3634`) PASS. Ölçümler: [ADR-0016 §18.6](decisions/0016-yerel-kindora-kisitlamasi-poc.md).
    - Önceki üç tur başarısız oldu; **hiçbiri ürün kodu değişikliği gerektirmedi:** [48040222130](https://github.com/mehmetakarim/Kindora/actions/runs/48040222130) ve [48041554875](https://github.com/mehmetakarim/Kindora/actions/runs/48041554875) test yarışları (test, pencerenin göründüğü an ile iç durumun güncellenmesi arasındaki aralığı ve watchdog kararından sonraki kapanışı beklemiyordu); [48040674980](https://github.com/mehmetakarim/Kindora/actions/runs/48040674980) betik ölçüm kusuru (sorgu sıklığı 0,5 sn yaşayan helper'dan hesaplanıyordu).
  - **Regresyon (Windows CI), doğrulama dalı `wp-e6a`:** ürün kodu `017d7c2`'de; sonraki commit'ler yalnız testleri ve CI betiğini değiştirdi.
    - `017d7c2` PASS: [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48040237045), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48040245136), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48040251413), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48040270870), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48040277509), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48040284450), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48040289884).
    - `017d7c2` **FAIL** — yeni pencere testlerindeki aynı test yarışı yüzünden (bu iş akışları `cargo test -p windows-session` / workspace testlerini de çalıştırır): [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48040258478), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48040264687), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48040296447). Test düzeltmesinden sonra `afb3634` üzerinde: [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48042128754), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48042135232), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48042141597) PASS.
  - **`main`, `97539ff` — on bir iş akışının onu PASS, biri FAIL:** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48046143069), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48046143405), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48046143546), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48046143213), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48046143159), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48046143089), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48046144116), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48046143263), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48046143589), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48046143281) PASS; [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48046143098) **FAIL** — `surface_window.rs` içinde aynı aileden üçüncü test yarışı (pencere, iç kayıt güncellenmeden bir an önce görünür oluyordu).
    - **Kök neden düzeltildi (ürün kodu, `7617176`):** pencere artık gizli oluşturulur, kayıt güncellenir, sonra gösterilir; pencereyi görünür bulan gözlemci tutarlı durum ve sayaç görür. İş akışına gerçek pencere testlerinin 5 tekrarı eklendi (`e9bfc8a`).
    - Düzeltmeden sonra, dal `wp-e6a`: [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48047882117) (`7617176`) ve [p1e6a (5 tekrar)](https://github.com/mehmetakarim/Kindora/actions/runs/48047957237) (`e9bfc8a`) PASS; [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48047895952) PASS; p1d: [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48047888922) PASS.
    - **`windows-bug012`: [48047901475](https://github.com/mehmetakarim/Kindora/actions/runs/48047901475) FAIL, yeniden çalıştırma [48049744695](https://github.com/mehmetakarim/Kindora/actions/runs/48049744695) PASS.** Düşen, E.6A ile ilgisi gösterilemeyen **önceden var olan** BUG-012 uçtan uca testidir: yeni helper kapılı agent'ta bir kez kendiliğinden yeniden bağlandı. Kök neden bilinmiyor; [OBS-014](solutions.md) olarak **açık**. Kararsız iş akışı PASS sayılmadı.
  - **Düzeltmeyi içeren `main`, `81d3b8f` — on bir iş akışının hepsi PASS:** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48051443950), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48051443972), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48051444140), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48051444157), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48051444061), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48051444096), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48051444073), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48051443945), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48051444134), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48051443994), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48051444004). Geliştirme/CI kabulüdür; Lenovo kabulü değildir. OBS-014 açık kaldığı için `windows-bug012` kararsızlık riski sürüyor. Bu sonuçları kaydeden commit yalnız belge değiştirir; onun çalıştırmaları ayrıca izlenir.
  - **E.6A CI kabulü — `main`, `1f6890b` — on bir iş akışının hepsi PASS (2026-12-08, bağımsız doğrulandı):** [p1a](https://github.com/mehmetakarim/Kindora/actions/runs/48055000372), [p1b](https://github.com/mehmetakarim/Kindora/actions/runs/48055000387), [p1c](https://github.com/mehmetakarim/Kindora/actions/runs/48055000532), [p1d](https://github.com/mehmetakarim/Kindora/actions/runs/48055000437), [p1e1](https://github.com/mehmetakarim/Kindora/actions/runs/48055000326), [p1e3](https://github.com/mehmetakarim/Kindora/actions/runs/48055000557), [p1e4](https://github.com/mehmetakarim/Kindora/actions/runs/48055000497), [p1e5a](https://github.com/mehmetakarim/Kindora/actions/runs/48055000484), [p1e5b](https://github.com/mehmetakarim/Kindora/actions/runs/48055000570), [p1e6a](https://github.com/mehmetakarim/Kindora/actions/runs/48055000411), [bug012](https://github.com/mehmetakarim/Kindora/actions/runs/48055000425). Lenovo kabulü ve tam ekran güvenlik doğrulaması yapılmadı.
  - **NOT RUN:**
    - Lenovo; gerçek konsol oturumu; çoklu monitör; %125/%150 ölçek; Windows Home; ayrı standart hesap.
    - Sürecin tamamının donması (bütün iş parçacıkları askıda) — watchdog bu durumu kapsamaz ([ADR-0016 §18.5](decisions/0016-yerel-kindora-kisitlamasi-poc.md)).
    - Oturum kilidi, uyku/uyanma, kullanıcı değiştirme ve UAC güvenli masaüstü sırasında pencere.
    - Ölçümlerin dağılımı (değerler tek çalıştırmadandır).
    - Tam ekran, üstte kalma, odak ve kullanıcı kurtarma testleri — E.6B (taslak: ADR-0016 §18.9).
- **Yayın durumu:** Yok (yeni prerelease oluşturulmadı).

### TASK-009 — P1.D: Bağımsız Session Helper ve güvenilir arka plan kullanım süresi

- **Öncelik:** Yüksek
- **Durum:** Tamamlandı — **Lenovo Acceptance PASS** (D-01…D-10: 10/10, kullanıcı raporu, 2026-10-31). Bu bir geliştirme/test kabulüdür; **üretim yayını değildir**.
- **Amaç ve kapsam:**
  - Masaüstü kapalıyken de mevcut Windows oturumunda çalışan bağımsız helper ile kullanım süresi ölçümü.
  - Oturum açılışında kontrollü başlatma; güvenli kurulum ve kaldırma.
  - Kapsam dışı: zorunlu kilit, site engelleme, uygulama sonlandırma, uzaktan ebeveyn kontrolü.
- **Kabul kriterleri:**
  - [x] Helper masaüstünden bağımsız çalışıyor (`kindora-helper activity`; macOS e2e + CI).
  - [x] Masaüstü kapalıyken kullanım süresi artıyor (macOS e2e; CI: enjekte girdiyle aktif 0 → 24 sn).
  - [x] Masaüstü tekrar açıldığında gerçek toplam gösteriliyor (agent'tan; CI).
  - [x] Tek bir etkinlik raporlayıcısı kabul ediliyor:
    - agent kiralaması; köprü, tek seferlik ve ikinci arka plan helper'ı reddedilir;
    - oturum başına tek örnek.
  - [x] Agent/helper yeniden bağlantısı çalışıyor (agent yeniden başlatma, helper sonlandırma ve görevle yeniden başlatma).
  - [x] SQLite süreleri korunuyor (şema v1 değişmedi; yeniden kurulum ve kaldırma veriyi korur).
  - [x] Windows oturum başlangıcıyla helper kontrollü açılıyor. Kullanıcı başına Zamanlanmış Görev; CI'da görev elle tetiklendi; **gerçek oturum açılışı NOT RUN**.
  - [x] Kurulum ve kaldırma güvenli: idempotent; yalnız Kindora kayıtları; kendini yükseltmez; veri yalnız onayla silinir; 1060 doğrulaması.
  - [x] P1.A/B/C testleri bozulmuyor (`windows-p1a/b/c` + P1A-C betiği p1d iş akışında).
  - [x] IPC güvenliği korunuyor (yeni komut yok; helper politikası ve BUG-003 ACE düzeltmesi değişmedi).
  - [x] Windows CI başarılı.
  - [x] Prerelease ve checksum yayımlandı.
  - [x] **Lenovo arka plan ölçümü kabulü (D-01…D-10)** — 10/10 PASS (`p1d-windows-test.1`, mevcut Lenovo hesabı, kullanıcı raporu, 2026-10-31). Kabul tablosu aşağıda.
    - **D-05 geçmişi (P1.D.1):**
      - İlk Lenovo denemesinde yeniden başlama gözlenmedi. Kontrolün `NextRunTime`'dan sonra yapıldığı doğrulanmadı.
      - P1.D.1 araştırması: CI'da gerçek 5 dk'lık zaman tetikleyicisi helper'ı yeniden başlattı (olay 107/129). `0x800710E0` = "örnek zaten çalışıyor" reddi (olay 322). Yazılım hatası bulunamadı ([NOTE-010](solutions.md)).
      - CI kanıtı `2e340d3`:
        - [p1d 41100377217](https://github.com/mehmetakarim/Kindora/actions/runs/41100377217) — PASS; p1a/p1b/p1c regresyonu da PASS.
        - Akış: kill 17:53:48 → olay 107 17:58:13 → yeni helper. Olay 129'daki süreç yeni helper'ın üst süreci; olay 110 yok.
        - Raporlayıcı `DESKTOP_BRIDGE` → `BACKGROUND_LOGON_TASK`. Günlük toplam 362 sn, kurulumdan beri geçen 364 sn'yi aşmadı.
      - Tekrar rehberi: [p1d-d05-retest-tr.md](background/p1d-d05-retest-tr.md). Yeni prerelease gerekmedi.
      - Tekrar testinde D-05 PASS (aşağıdaki tablo).
- **Lenovo kabul tablosu (gerçek cihaz; CI kanıtından ayrıdır):**

  | Test | Sonuç | Kanıt (kullanıcı raporu) |
  |---|---|---|
  | D-01 | PASS | Agent LocalService / Auto / Running; bağımsız helper ve Zamanlanmış Görev |
  | D-02 | PASS | Masaüstü, arka plan raporlayıcısını ve tanılama bilgilerini gösterdi |
  | D-03 | PASS | Masaüstü kapalıyken kullanım toplamı arttı |
  | D-04 | PASS | `BACKGROUND_LOGON_TASK` önceliği; ikinci raporlar reddedildi |
  | D-05 | PASS | Helper PID 32380 sonlandırıldı. Planlı tetikleme `NextRunTime` 31.10.2026 00:29:04; `LastRunTime` 00:29:05'te yeni PID 22152 başladı; raporlayıcı `BACKGROUND_LOGON_TASK`. Günlükte `previous_exit state=unclean previous="pid=32380 …"`, `helper_started pid=22152 kind=BACKGROUND_LOGON_TASK`, `connected`, `reporter_active`. |
  | D-06 | PASS | Agent PID 26112 → 34656; helper PID 22152 korundu, `reconnects=1`; SQLite süreleri korundu |
  | D-07 | PASS | Kilitli süre 0 → 152 sn; agent ve helper çalışmaya devam etti |
  | D-08 | PASS | Oturum kapatılıp mevcut Lenovo hesabına giriş yapıldı; yeni helper PID 20380, oturum 2, `BACKGROUND_LOGON_TASK` |
  | D-09 | PASS | Windows yeniden başlatıldı; agent PID 6952, helper PID 11408; kullanım verileri korundu |
  | D-10 | PASS | Görev ve görev klasörü, program klasörü kaldırıldı; `sc.exe query KindoraAgentDev` → 1060; Kindora süreci yok; SQLite ve günlükler korundu |
  | D-11 (uyku, isteğe bağlı) | NOT RUN | Raporlanmadı |
  | D-12 (kullanıcı değiştirme, isteğe bağlı) | NOT RUN | Raporlanmadı |

- **Açık gözlem (hata olarak sınıflandırılmadı):** D-08 ve D-09'da günlükte `event=session_ending`, ardından bir sonraki açılışta `event=previous_exit state=unclean` görüldü. Kabulü engellemedi; nedeni açıklanmadı ([OBS-011](solutions.md)).
- **Bağımlılıklar:** TASK-008.
- **İlgili dosyalar:**
  - `crates/windows-session/src/{lib,main,instance,session_end}.rs`
  - `crates/windows-agent/src/{screen_time,service}.rs`, `crates/windows-agent/tests/background_helper_e2e.rs`
  - `crates/agent-core/src/{lib,handler,connection}.rs`, `crates/ipc-protocol/src/message.rs`
  - `apps/desktop/src/` (raporlayıcı tanılaması)
  - `packaging/p1d/`, `ci/p1d-background-e2e.ps1`, `.github/workflows/windows-p1d.yml`
  - Rapor: [background/p1d-background-helper.md](background/p1d-background-helper.md); karar: [ADR-0015](decisions/0015-bagimsiz-session-helper-ve-oturum-acilisi.md)
- **Doğrulama sonucu:**
  - **macOS:** kök Rust testleri, masaüstü Rust 14, Vitest 42; fmt, clippy (macOS + SQLite'sız crate'ler için Windows hedefi), ESLint, Prettier, vue-tsc — PASS. Ayrıntı: [rapor §6](background/p1d-background-helper.md#6-macos-testleri-2026-10-30).
  - **Windows CI `293e06a`:**
    - Çalıştırmalar: [p1d 41049107378](https://github.com/mehmetakarim/Kindora/actions/runs/41049107378), [p1c 41049107529](https://github.com/mehmetakarim/Kindora/actions/runs/41049107529), [p1b 41049107532](https://github.com/mehmetakarim/Kindora/actions/runs/41049107532), [p1a 41049107436](https://github.com/mehmetakarim/Kindora/actions/runs/41049107436) — PASS.
    - Windows'ta `session_end` testi gerçek `WM_ENDSESSION` ile, `background_helper_e2e` de konsol agent'la geçti.
    - **P1D betiği (paket betikleriyle, LocalService):**
      - Kurulum: servis `AUTO_START`, 3 kademeli kurtarma eylemi.
      - Görev: oturum açılışı tetikleyicisi + 1 dk zaman tetikleyicisi; `Limited`/`Interactive`; pilde çalışır; `PT0S`; `IgnoreNew`; `conhost --headless`.
      - Görev helper'ı oturum 2'de başlattı; raporlayıcı `BACKGROUND_LOGON_TASK`.
      - Masaüstü açıkken köprü reddedildi. Masaüstü kapalıyken helper çalışmayı sürdürdü (enjekte girdiyle aktif 0 → 24 sn); yeniden açınca toplam korundu.
      - İkinci örnek 53 ms'de çıktı; tek seferlik rapor `applied=false`.
      - Helper sonlandırılınca kiralama 339 ms'de boşaldı; görev helper'ı 23 sn'de yeniden başlattı (`previous_exit=unclean`).
      - Agent yeniden başlatması: 58 → 61 sn, çift sayım yok.
      - Yeniden kurulum idempotent; veritabanı korundu.
      - Kaldırma: `1060`, görev/süreç/klasör kaldırıldı, veri korundu. `-DeleteData -Yes` veriyi sildi.
    - **CI'da bulunan ve düzeltilen:** [NOTE-009](solutions.md) (görev denetimi + zaman tetikleyicisi), [BUG-006](solutions.md) (zamanlamaya bağlı test), PowerShell tek elemanlı dizi sayımı.
    - **NOT RUN:** gerçek oturum açılışı, oturum kapatma, kullanıcı değiştirme, Windows yeniden başlatma, uyku, standart kullanıcı, Windows Home.
- **Yayın durumu:**
  - Prerelease [`p1d-windows-test.1`](https://github.com/mehmetakarim/Kindora/releases/tag/p1d-windows-test.1).
  - [Çalıştırma 41051052140](https://github.com/mehmetakarim/Kindora/actions/runs/41051052140); hedef `293e06a`; `latest` değil.
  - ZIP SHA-256 `1bcfa4d903c96ad169a23b210803e2879d52b85e3fca2d6f956dfbeccf768ca9` (5 034 660 bayt); macOS'ta indirilip doğrulandı.

### TASK-008 — P1.C: Yerel kullanım süresi motoru ve Filiz mola deneyimi

- **Öncelik:** Yüksek
- **Durum:** Tamamlandı. **Kabul edildi — Lenovo temel kullanım süresi kabulü PASS** (kullanıcı raporu, P1.D mesajı, 2026-10-30).
- **Amaç ve kapsam:** Gerçek kullanım süresi ölçümü (ACTIVE/IDLE/SESSION_LOCKED/SUSPENDED/UNKNOWN), yerel SQLite, agent tarafında doğrulanan yerel kurallar (DEV test dosyası), Filiz mola hatırlatmaları. Kapsam dışı: kilit, program kapatma, internet/erişim engelleme, ebeveyn yetkilendirmesi, ayrı widget penceresi.
- **Kabul kriterleri:**
  - [x] Aktif ve boşta kalma ayrımı çalışıyor (benzetim testleri; CI'da gerçek `GetLastInputInfo` → `ACTIVE`).
  - [x] Uyku süresi aktif kullanıma eklenmiyor (benzetim; gerçek uyku CI'da yapılamaz).
  - [x] Günlük toplam tutarlı (gün bölme, saat değişikliği testleri).
  - [x] SQLite kayıtları yeniden başlatmada korunuyor (macOS e2e; CI LocalService 21 sn → 21 sn).
  - [x] Yerel politikalar doğrulanıyor (bozuk → son geçerli, eski sürüm reddi; CI'da LocalService ile).
  - [x] Kalan süre gerçek veriden hesaplanıyor (agent `GET_SCREEN_TIME`).
  - [x] Filiz doğru zamanda mola hatırlatıyor (benzetim + Vitest; tek seferlik bildirim kimlikleri).
  - [x] Limit dolunca zorunlu kilit yok (yalnız `LIMIT_REACHED` bildirimi).
  - [x] Agent bağlantı kaybı doğru yönetiliyor (bağlantı yokken kullanım verisi gösterilmez).
  - [x] Mevcut IPC güvenliği korunuyor (helper politikası değişmedi; yeni komutlar sınırlı ve test edildi).
  - [x] P1.A ve P1.B regresyonu geçiyor (`windows-p1a`, `windows-p1b` PASS).
  - [x] Windows CI başarılı.
  - [x] Prerelease yayımlandı.
  - [x] **Lenovo kullanım süresi kabulü** (`p1c-windows-test.1`, kullanıcı raporu):
    - C-01…C-10 temel kabul PASS.
    - C-11 (isteğe bağlı, bozuk kural) NOT RUN.
    - Windows uyku testinde uyku sayacı 0 kaldı, **ölçülemeyen** süre arttı; aktif süre artmadı. README C-08 bunu kabul ediyor ("uyku veya ölçülemeyen"). Neden doğrulanmadı: güç olayı gelmemiş veya helper raporu eskimiş olabilir. P1.D'de bütün güç olayları agent kaydına yazılır.
    - Agent yeniden başlatmasından sonra SQLite süreleri korundu.
    - Agent servisi STOPPED; `sc delete` sonrası `1060` doğrulandı.
    - Ayrı sonuç olarak raporlanmayanlar: %125/%150 ölçek.
- **Bağımlılıklar:** TASK-007.
- **İlgili dosyalar:** `crates/screen-time/`, `crates/windows-agent/src/{platform,screen_time,service}.rs`, `crates/windows-session/src/activity.rs`, `crates/ipc-protocol/src/{message,bridge}.rs`, `crates/agent-core/src/{lib,handler}.rs`, `apps/desktop/src/`, `ci/p1a-localservice-e2e.ps1` (`-ScreenTime`), `.github/workflows/windows-p1c.yml`, `packaging/p1c/README-TEST-TR.md`. Rapor: [screen-time/p1c-screen-time.md](screen-time/p1c-screen-time.md); karar: [ADR-0014](decisions/0014-yerel-kullanim-suresi-motoru.md).
- **Doğrulama sonucu:**
  - **macOS:** kök Rust 82 test (benzetim senaryoları 1–10, SQLite migration/kurtarma, süreç e2e), masaüstü Rust 14, Vitest 39; fmt, clippy, ESLint, Prettier, vue-tsc, build. Windows hedefli clippy yalnız SQLite'sız crate'lerde ([NOTE-006](solutions.md)). Gerçek Tauri penceresi agent'a bağlandı; görsel ekran görüntüsü NOT RUN.
  - **Windows CI** [p1c 40926272301](https://github.com/mehmetakarim/Kindora/actions/runs/40926272301) / [p1b 40926272192](https://github.com/mehmetakarim/Kindora/actions/runs/40926272192) / [p1a 40926272444](https://github.com/mehmetakarim/Kindora/actions/runs/40926272444) — PASS. Ayrıntı: [rapor §9](screen-time/p1c-screen-time.md#9-windows-ci-sonuçları).
- **Yayın durumu:** Prerelease [`p1c-windows-test.1`](https://github.com/mehmetakarim/Kindora/releases/tag/p1c-windows-test.1); [çalıştırma 40928512931](https://github.com/mehmetakarim/Kindora/actions/runs/40928512931); hedef `584f4d1`; `latest` değil. ZIP SHA-256 `91c8e88035e331b21bcfbcde863c26f2a0847411a87c8662a16b531ac950868a`.

### TASK-007 — P1.B: Windows masaüstü kabuğu ve oturum deneyimi

- **Öncelik:** Yüksek
- **Durum:** Tamamlandı. **Kabul edildi — Lenovo GUI Acceptance PASS** (kullanıcı raporu, P1.C mesajı, 2026-10-29).
- **Amaç ve kapsam:**
  - Mevcut Windows hesabında çalışan, gerçek agent bağlantısına sahip ilk Kindora masaüstü uygulaması (Tauri 2 + Vue 3).
  - Kapsam dışı: kilit, engelleme, filtreleme, süre sınırı.
- **Kabul kriterleri:**
  - [x] Windows masaüstü uygulaması derleniyor (CI: `kindora-desktop.exe` + NSIS).
  - [x] Vue arayüzü gerçek Tauri uygulamasında açılıyor (macOS'ta elle; Windows CI'da gerçek pencere, `MainWindowHandle` ≠ 0).
  - [x] Agent durumu gerçek IPC verisinden geliyor (helper köprüsü; demo yalnız Tauri dışında ve etiketli).
  - [x] LocalService güvenlik politikası korunuyor. Politika kodu değişmedi; farklı klasördeki helper reddediliyor; `OpenProcess=5` düzeltmesi CI'da yeniden doğrulandı.
  - [x] Agent kapalıyken arayüz kontrollü davranıyor ("Bağlantı yok", geri çekilme, yoğun döngü yok).
  - [x] Agent yeniden başlayınca bağlantı kurtarılıyor (CI servis: 438 ms; konsol: 242 ms).
  - [x] Desktop normal şekilde kapanıyor (CI: `WM_CLOSE` → 880 ms; helper sızıntısı yok; servis çalışmaya devam ediyor).
  - [x] Engelleyici ekran veya kullanım kilidi yok.
  - [x] Önceki P1.A testleri bozulmadı (`windows-p1a` PASS).
  - [x] CI başarılı.
  - [x] Prerelease ve checksum yayımlandı.
  - [x] Proje hafızası ve belgeler güncellendi.
  - [x] **Lenovo GUI kabulü** — PASS (kullanıcı raporu, `p1b-windows-test.1`): Windows GUI açıldı; LocalService agent bağlantısı çalıştı; gerçek agent bilgileri göründü; servis durunca "Bağlantı yok", yeniden başlayınca otomatik bağlantı; Filiz'in görsel durumu değişti; X ile kapatınca desktop ve helper süreçleri sonlandı.
  - Operasyonel not: son `sc.exe delete` isteği başarıyla kabul edildi; ardından `1060` doğrulaması yapılmadığı için servisin silindiği ayrıca kanıtlanmış sayılmaz. Kullanıcının raporladığı maddeler dışındaki B tablosu satırları (ör. %125/%150 ölçek, Görev Yöneticisi ile helper sonlandırma) ayrı sonuç olarak raporlanmadı.
- **Bağımlılıklar:** TASK-006.
- **İlgili dosyalar:** `apps/desktop/`, `crates/ipc-protocol/src/bridge.rs`, `crates/windows-session` (`bridge`), `crates/windows-agent/tests/bridge_lifecycle.rs`, `ci/p1a-localservice-e2e.ps1`, `.github/workflows/windows-p1b.yml`, `packaging/p1b/README-TEST-TR.md`, `.gitattributes`. Rapor: [desktop/p1b-desktop-shell.md](desktop/p1b-desktop-shell.md); karar: [ADR-0013](decisions/0013-masaustu-kabugu-helper-koprusu.md).
- **Doğrulama sonucu:**
  - **macOS:** kök 42 test; masaüstü Rust 13 test; Vitest 22 test; lint, typecheck, build, clippy (macOS + Windows hedefi); gerçek Tauri penceresiyle elle yaşam döngüsü — PASS.
  - **Windows CI** [40754107950](https://github.com/mehmetakarim/Kindora/actions/runs/40754107950): 37 kök + 8 masaüstü + 22 ön yüz testi, Tauri paketi, LocalService + köprü + GUI duman testi — PASS.
  - **Bulunan ve düzeltilen hatalar:** [BUG-004](solutions.md) (CRLF checkout), [BUG-005](solutions.md) (.NET BOM).
- **Yayın durumu:**
  - Prerelease [`p1b-windows-test.1`](https://github.com/mehmetakarim/Kindora/releases/tag/p1b-windows-test.1).
  - [Çalıştırma 40755951911](https://github.com/mehmetakarim/Kindora/actions/runs/40755951911); hedef `2fb82cf`; `latest` değil.
  - ZIP SHA-256 `ab55cb4afcb5132ddc921650932263ea6727a184ba70b401d4b9d86eb460beae`.

### TASK-006 — P1.A.2: LocalService IPC kimlik doğrulama düzeltmesi (BUG-003)

- **Öncelik:** Yüksek
- **Durum:** Tamamlandı (2026-10-28). CI'da ve kullanıcının Lenovo cihazında (W-10) doğrulandı.
- **Amaç ve kapsam:**
  - Kullanıcının cihazında görülen `os_errors=OpenProcess=5` / `Unauthorized(ExePathUnknown)` hatasını, LocalSystem'e geçmeden ve kimlik doğrulamayı gevşetmeden çözmek.
  - Mevcut Windows hesabı ürün kararını kaydetmek.
  - Yeni komut eklenmedi; P1.B kapsam dışı.
- **Kabul kriterleri:**
  - [x] Kök neden: kullanıcı süreçlerinin varsayılan DACL'i LocalService'e izin vermiyor ([BUG-003](solutions.md)).
  - [x] En az yetkili düzeltme: helper kendi DACL'ine LocalService için yalnız `PROCESS_QUERY_LIMITED_INFORMATION` ekliyor. Protokol, komutlar ve politika değişmedi.
  - [x] Ürün kararı: mevcut Windows hesabı, ayrı çocuk hesabı zorunlu değil ([ADR-0012](decisions/0012-mevcut-windows-hesabinda-calisma.md)). AGENTS.md ve ADR-0006/0011 güncellendi.
  - [x] macOS testleri: 38 test, clippy macOS ve Windows hedefi PASS.
  - [x] Windows CI [40720517755](https://github.com/mehmetakarim/Kindora/actions/runs/40720517755) (push, `a031ab7`):
    - 33 test PASS, clippy, release derleme.
    - LocalService servis uçtan uca testi PASS ([ci/p1a-localservice-e2e.ps1](../ci/p1a-localservice-e2e.ps1)).
  - [x] PowerShell uyumu: servis kurma/başlatma/durdurma/silme komutları (`sc.exe --%`) CI'da Windows PowerShell 5.1 ile çalıştırıldı.
  - [x] Prerelease [`p1a-windows-test.2`](https://github.com/mehmetakarim/Kindora/releases/tag/p1a-windows-test.2):
    - [Çalıştırma 40720830232](https://github.com/mehmetakarim/Kindora/actions/runs/40720830232); hedef `a031ab7`.
    - `latest` değil. macOS'ta indirilip SHA-256 doğrulandı.
  - [x] Test rehberi mevcut hesaba göre sadeleştirildi; başına "Hızlı test" bölümü eklendi.
  - [x] Kullanıcının Lenovo cihazında `p1a-windows-test.2` testi (kullanıcı raporu, P1.B mesajı): ZIP SHA-256, servis kaydı, LocalService başlatma, RUNNING, named pipe iletişimi, helper PING, exe yolu doğrulaması, `os_errors=-`, `outcome=PeerClosed requests=1 errors=0`, servis STOPPED ve silme — **PASS**. **W-10 cihazda PASS.**
- **Bağımlılıklar:** TASK-005; kullanıcının `test.1` sonucu.
- **İlgili dosyalar:**
  - `crates/ipc-protocol/src/transport/windows_pipe.rs`
  - `crates/windows-session/src/main.rs`
  - `crates/windows-agent/tests/windows_pipe_smoke.rs`
  - `ci/p1a-localservice-e2e.ps1`
  - `.github/workflows/windows-p1a.yml`
  - `packaging/p1a/README-TEST-TR.md`
- **Doğrulama sonucu:** CI'daki LocalService servis testi (runneradmin, oturum 2, PowerShell 5.1.20348):
  - ACE'siz istemci: `OpenProcess=5` → `Unauthorized(ExePathUnknown)`. Cihaz hatasının yeniden üretimi.
  - Helper PING/STATUS/HEALTH: `exit=0`, `os_errors=-`, `run_mode=SERVICE`.
  - Farklı dizindeki kopya: `ExeDirMismatch`.
  - Servis durdu ve silindi (1060).
  - Helper DACL'i önce `D:(A;;0x1fffff;;;LA)(A;;0x1fffff;;;BA)(A;;0x1fffff;;;SY)`, sonra başına `(A;;0x1000;;;LS)` eklendi.
  - **CI, cihaz kabulü değildir.**
- **Yayın durumu:**
  - Prerelease — Not for Production.
  - ZIP SHA-256 `db0ad4dd8e2ef4cf10b57d1da5aea74aaf9bdce83df20135ea7a8d7ab6c15489`.

### TASK-005 — P1.A.1: Windows CI derlemesi, test paketi, prerelease hazırlığı

- **Öncelik:** Yüksek
- **Durum:** Tamamlandı (2026-10-28) — Windows CI ve prerelease başarılı. **Gerçek cihaz testleri (W-01…W-12) kullanıcıda bekliyor**; bu görev Windows kabulü anlamına gelmez.
- **Amaç ve kapsam:** macOS'ta yerel Windows VM kurmadan GitHub-hosted `windows-2022` üzerinde derleme/test, taşınabilir test paketi, kontrollü prerelease. P1.B (kullanım kilidi) kapsam dışı.
- **Kabul kriterleri:**
  - [x] [`.github/workflows/windows-p1a.yml`](../.github/workflows/windows-p1a.yml): push(main) + workflow_dispatch, `contents: read`, resmi eylemler commit SHA ile sabit, `--locked`.
  - [x] fmt / check / test / clippy `-D warnings` / release build / EXE varlığı / paket ve SHA-256 doğrulaması.
  - [x] Windows'a özgü güvenli smoke testleri (yönetici/servis gerektirmez) ve CI'ın neyi doğrulayamadığı belgelendi.
  - [x] Test paketi rehberi: [packaging/p1a/README-TEST-TR.md](../packaging/p1a/README-TEST-TR.md).
  - [x] Prerelease yalnız elle tetiklenir, aynı çalıştırmanın artifact'ını kullanır, `--latest=false`, `contents: write` yalnız o işte.
  - [x] Gerçek CI çalıştırması başarılı: push [40667341733](https://github.com/mehmetakarim/Kindora/actions/runs/40667341733) ve elle tetiklenen [40667562920](https://github.com/mehmetakarim/Kindora/actions/runs/40667562920) (commit `17195b5`). Önceki iki başarısız çalıştırma gerçek hatalarla düzeltildi: [BUG-001](solutions.md#bug-001--süreç-düzeyi-testler-kindora-helper-ikilisini-bulamıyor-temiz-derleme), [BUG-002](solutions.md#bug-002--ci-hash-dosyaları-crlf-ile-yazılıyor-linuxmacos-sha256sum--c-başarısız).
  - [x] Prerelease [`p1a-windows-test.1`](https://github.com/mehmetakarim/Kindora/releases/tag/p1a-windows-test.1) — prerelease, `latest` değil, hedef `17195b5`; dosyalar macOS'ta indirilip SHA-256 ile doğrulandı.
  - [ ] Kullanıcının gerçek Windows cihazında W-01…W-12 — **bekliyor**.
- **Bağımlılıklar:** TASK-004
- **İlgili dosyalar:** workflow, `packaging/p1a/`, `crates/windows-agent/tests/windows_*.rs`, [agent/p1a-windows-agent.md §5a](agent/p1a-windows-agent.md)
- **Doğrulama sonucu:** Windows Server 2022 runner (`runneradmin`, oturum 2): fmt, check, **32 test** (agent-core 11, ipc-protocol 13, pipe smoke 7, süreç e2e 1), clippy `-D warnings`, release derleme, paket doğrulaması — PASS. Ölçümler: pipe kopma tespiti 0 ms, boşta kapanma 441–445 ms (400 ms ayar), `TerminateProcess` sonrası tespit ≤ 3–5 ms, ad gaspı/ikinci agent → `ERROR_ACCESS_DENIED (5)`. **CI, Windows 11 Home/Pro etkileşimli cihaz kabulünün yerine geçmez.**
- **Yayın durumu:** Prerelease — Not for Production. ZIP SHA-256 `8432f367adf62c62aa35a0cf2974e652bad122fe4f1abdf08e1d2fa0a84bcb66`.

### TASK-004 — P1.A: Windows Agent & Session Helper ilk prototipi

- **Öncelik:** Yüksek
- **Durum:** Devam ediyor — kod, macOS testleri ve Windows CI hazırlığı (TASK-005) tamam; **gerçek Windows cihaz kabulü yapılmadı**.
- **Amaç ve kapsam:** Rust workspace; servis yaşam döngüsü olan agent; kullanıcı oturumunda helper; erişim kısıtlı yerel IPC; yalnız `PING`/`GET_STATUS`/`HEALTH_CHECK`. Kullanım kilidi, politika motoru, Supabase/Flutter/Tauri, otomatik kurulum kapsam dışı.
- **Kabul kriterleri:**
  - [x] Rust workspace (`Cargo.toml`, `crates/` altında 4 crate).
  - [x] Agent (`kindora-agent`) ve helper (`kindora-helper`) ayrı çalıştırılabilir ikililer (macOS'ta çalıştırıldı).
  - [x] IPC sözleşmesi tanımlı ([P1.A raporu §3](agent/p1a-windows-agent.md)).
  - [x] Güvenli komut sınırı: yalnız 3 komut; `LOCK`/`UNLOCK`/`PROCESS_KILL` → `UNKNOWN_COMMAND` (test edildi).
  - [x] Mevcut ortamda mümkün testler çalıştırıldı: 32 birim + 6 süreç düzeyi e2e (Unix dev taşıması, 5 tekrar), clippy macOS + Windows hedefi.
  - [x] Windows'a özgü doğrulanmayan davranışlar W-01…W-12 olarak listelendi.
  - [x] Kullanıcı dosyaları korundu (tasarım dosyaları değişmedi).
  - [x] Hafıza belgeleri güncellendi.
  - [ ] Windows kabulü (W-01…W-12) — **NOT RUN / BLOCKED**.
- **Bağımlılıklar:** TASK-003; Windows test ortamı.
- **İlgili dosyalar:** [Cargo.toml](../Cargo.toml), `crates/`, [agent/p1a-windows-agent.md](agent/p1a-windows-agent.md), [ADR-0011](decisions/0011-p1a-crate-yapisi-ve-gelistirme-tasimasi.md)
- **Doğrulama sonucu:** macOS: build/test/clippy PASS; Windows hedefi: `cargo check`/`clippy` PASS (yalnız derleme). Windows çalıştırma testleri: NOT RUN; MSVC bağlama: BLOCKED. Ayrıntı: [P1.A raporu §5](agent/p1a-windows-agent.md).
- **Yayın durumu:** Kod `feat(agent): add P1A Windows IPC prototype and CI build` commit'iyle `origin/main`'e gönderilir; Windows kabulü bekliyor.

### TASK-003 — Phase T0: teknik uygulanabilirlik ve uygulama planı

- **Öncelik:** Yüksek
- **Durum:** Tamamlandı (2026-10-28) — **yalnızca teknik araştırma ve dokümantasyon**. Uygulama ve prototip başlatılmadı.
- **Amaç ve kapsam:** Kindora kilidi, Windows Agent, Supabase güvenliği, çevrimdışı politika ve istemci entegrasyonu için araştırma, mimari öneri, risk kaydı ve faz planı. Kod, paket kurulumu ve Supabase projesi kapsam dışı; T0 belgelerinin commit/push'u kullanıcı onayıyla yapıldı.
- **Kabul kriterleri:**
  - [x] [docs/feasibility/](feasibility/README.md) altında 8 belge (T0-A…E, risk kaydı, yol haritası, README).
  - [x] ADR-0006…0010 **Önerildi** durumunda; hiçbiri kabul edilmiş sayılmadı.
  - [x] Önemli API/kota/sürüm iddiaları resmi kaynak bağlantılı; iddialar [Resmi kaynak]/[Çıkarım]/[PoC gerekli] etiketli.
  - [x] Belgeler arası bağlantılar geçerli.
  - [x] Kullanıcı kabulü: T0 dokümantasyon kararı **PASS** (GATE T0-A…E, yalnız plan kabulü; 2026-10-28).
- **Teknik araştırma (yapıldı):** Microsoft Learn (Session 0, `WTSQueryUserToken`, `LockWorkStation`, servis DACL'leri, named pipe güvenliği, low-level hook, Assigned Access), Supabase (pricing, Realtime authorization, JWT/Auth Hooks), Tauri (WebView2), SQLite (WAL), Bootstrap 6 resmi blog.
- **Prototip / entegrasyon doğrulaması (yapılmadı):**
  - Windows prototipleri (kullanım kilidi A-01…A-12, servis/helper, DPI/WebView2): **NOT RUN**
  - Supabase testleri (eşleştirme, RLS, komut kuyruğu): **NOT RUN**
  - Flutter entegrasyon testleri: **NOT RUN**
  - SQLite dayanıklılık testleri: **NOT RUN**
  - Araştırma macOS üzerinde yapıldı. [Risk kaydındaki](feasibility/risk-register.md) hiçbir risk kapatılmadı.
- **Bağımlılıklar:** TASK-002
- **İlgili dosyalar:** [feasibility/](feasibility/README.md), [risk-register.md](feasibility/risk-register.md), [implementation-roadmap.md](feasibility/implementation-roadmap.md), [decisions/](decisions/README.md)
- **Doğrulama sonucu:** Dokümantasyon PASS (8 feasibility belgesi, 5 ADR önerisi, göreli bağlantılar 0 kırık, tasarım dosyaları değişmedi, gizli bilgi yok). Teknik uygulama: NOT RUN.
- **Yayın durumu:** `docs: complete Kindora T0 feasibility and architecture assessment` commit'i ile `origin/main`'e gönderilir (SHA sonraki belge güncellemesinde/`git log` ile doğrulanır).

### TASK-002 — Git depo temeli ve yazar (attribution) politikası (Phase M0.1)

- **Öncelik:** Yüksek
- **Durum:** Tamamlandı (2026-10-28)
- **Amaç ve kapsam:** Yerel Git deposu, `origin` remote, depo-yerel Git kimliği, Claude Code attribution ayarları, `.gitignore`, Git katkıcı politikası ve onaylı ürün kararlarının (A–D) belgelere işlenmesi. Commit/push ve uygulama geliştirme kapsam dışı.
- **Kabul kriterleri:**
  - [x] `git init -b main`; var olan depo yeniden başlatılmadı (önceden depo yoktu).
  - [x] `origin` = `https://github.com/mehmetakarim/Kindora.git`; uzak depo boş olduğu doğrulandı (geçmiş yok).
  - [x] Yerel kimlik `Mehmet Akar <11380904+mehmetakarim@users.noreply.github.com>` (GitHub noreply; ID 11380904 `gh api user` ile hesapla eşleşti — Phase M0.2'de kullanıcı kararıyla gmail adresinden değiştirildi); global kimlik değiştirilmedi.
  - [x] `.claude/settings.json`: `attribution.commit` / `attribution.pr` boş + `includeCoAuthoredBy: false`.
  - [x] `.gitignore`: hafıza ve tasarım dosyaları izleniyor, yerel/gizli dosyalar dışlanıyor (`git check-ignore` ile doğrulandı).
  - [x] AGENTS.md §6 Git katkıcı politikası.
  - [x] Kararlar A–D: ADR-0001/0003 güncellendi, ADR-0004/0005 eklendi.
  - [x] İlk commit `64a05ac251cbe9737d4ec2642dd09ad24c6f1dd7` — `chore: initialize Kindora project memory and design foundation`, 38 dosya.
  - [x] İlk push `origin/main` — `git push -u origin main` başarılı; yerel `main` = `origin/main` = GitHub API `commits/main` SHA'sı.
  - [x] Depo görünürlüğü: kullanıcı kararıyla **Public** kalır.
- **Bağımlılıklar:** TASK-001
- **İlgili dosyalar:** [.gitignore](../.gitignore), [.claude/settings.json](../.claude/settings.json), [AGENTS.md](../AGENTS.md), [decisions/](decisions/README.md), [architecture.md](architecture.md), [brain.md](../brain.md)
- **Doğrulama sonucu:** PASS — author/committer `Mehmet Akar <11380904+mehmetakarim@users.noreply.github.com>` (GitHub `mehmetakarim` hesabına bağlı), commit mesajında AI attribution yok, GitHub dosya listesi yerelle aynı (38). Not: commit imzasız (GitHub "Unverified" — imzalama kurulmadı); `attribution.sessionUrl` Claude Code 2.1.71 şemasında yok.
- **Yayın durumu:** GitHub `origin/main` üzerinde (public).

### TASK-001 — Kindora proje hafızası ve AI çalışma protokolü kurulumu

- **Öncelik:** Yüksek
- **Durum:** Tamamlandı (2026-10-27)
- **Amaç ve kapsam:** Phase M0. AI araçları (Claude Code, Codex vb.) arasında bağlamı koruyan, Git ile sürümlenebilir hafıza yapısını kurmak. Uygulama kodu, bağımlılık kurulumu ve tasarım dosyası değişikliği kapsam dışı.
- **Kabul kriterleri:**
  - [x] `AGENTS.md`, `CLAUDE.md`, `brain.md`, `docs/architecture.md`, `docs/tasks.md`, `docs/decisions/README.md`, `docs/solutions.md` oluşturuldu.
  - [x] `CLAUDE.md` → `@AGENTS.md` referansı; `AGENTS.md` CLAUDE.md'yi içe aktarmıyor (döngü yok).
  - [x] Mimari belgede planlanan mimari ile gerçek durum ayrıldı; uygulanmamış bileşenler "Henüz uygulanmadı".
  - [x] Belge–tasarım çelişkileri kaydedildi, kendiliğinden kapatılmadı.
  - [x] Göreli Markdown bağlantıları geçerli.
  - [x] Tasarım dosyaları değiştirilmedi (SHA-256 öncesi/sonrası karşılaştırması).
  - [x] Hafıza dosyalarında gizli bilgi yok.
- **Bağımlılıklar:** Yok
- **İlgili dosyalar:** [AGENTS.md](../AGENTS.md), [CLAUDE.md](../CLAUDE.md), [brain.md](../brain.md), [architecture.md](architecture.md), [decisions/](decisions/README.md), [solutions.md](solutions.md)
- **Doğrulama sonucu:** CONDITIONAL PASS — dosya, bağlantı, döngü, gizli bilgi ve tasarım bütünlüğü kontrolleri geçti. Koşul: dizin git deposu değildi; Git/`.gitignore` kontrolü TASK-002'ye devredildi.
- **Yayın durumu:** Yayın yok (belge görevi; commit yapılmadı).

---

## Kayıtlı açık bulgular (görev değil — karar veya göreve dönüştürülmeyi bekliyor)

Kaynak: [Kindora Acceptance Report](../design/design_handoff_kindora/design_files/Kindora%20Acceptance%20Report.dc.html) (tasarım/teknik kabul bulguları; uygulama hatası değildir).

| ID | Bulgu | Önem | Bağlantı |
|---|---|---|---|
| OBS-01 | 1280×800 @%150 (etkin ~853 px) panel dar düzeni 972 px istiyor; yatay kaydırma kalıyor. Destek kararı gerekli. | Yüksek | GATE D, AGENTS.md §5.5 |
| OBS-02 | %125/%150 yalnızca CSS hesabıyla kontrol edildi; gerçek WebView2 ölçeklemesi test edilmedi. | Yüksek | GATE D |
| OBS-03 | 7 durumlu komut modeli prototipte yalnızca kilit komutunda; mola/ek süre/mod/kural kaydı da aynı modeli kullanmalı. | Orta | GATE B |
| OBS-04 | Çocuk uygulaması ve widget için dark tema kararı yok (öneri: MVP'de light). | Orta | — |
| OBS-05 | NVDA/Narrator ekran okuyucu testi yapılmadı. | Orta | GATE D |
| OBS-06 | Always-on-top widget'a klavye odağının nasıl geçeceği doğrulanmadı. | Orta | GATE D |
| OBS-07 | Mobil prototip eski kilit metinlerini içeriyor (birleşik kilit); mobil artık MVP kapsamında ve kilitler ayrı komut ([ADR-0001](decisions/0001-kindora-kullanim-kilidi-ana-kontrol.md), [ADR-0003](decisions/0003-flutter-ebeveyn-mobil-mvp.md)). | Orta | GATE E |
| OBS-08 | Filiz konsept çizim; nihai illüstrasyon ayrı kabul kapısında. | Düşük | Mascot Review |
