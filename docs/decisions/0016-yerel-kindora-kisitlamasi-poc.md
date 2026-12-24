# ADR-0016 — Yerel Kindora kısıtlaması PoC'si: durum/ekran ayrımı, zaman modeli, fail-open ve kurtarma

- **Tarih:** 2026-10-31
- **Durum:** **Mimari yönü kabul edildi** (kullanıcı, P1.E.2 yetkilendirmesi, 2026-12-07).
  - P1.E.2 (saf durum makinesi) uygulandı ve doğrulandı: §13.
  - Zaman güvenliği kararları (dönem değişiminde serbest bırakma, dönem = agent süreç ömrü) ve P1.E.3 (SQLite v2 adaptörü): §14.
  - P1.E.4 (DEV denetim dosyası: katı ayrıştırma + Windows dosya/ACL güveni; agent'a bağlı değil): §15.
  - P1.E.5A (agent entegrasyonu: tekrar oynatma koruması, çalışma dönemi, yedekli v2 geçişi; ekran ve IPC yok): §16.
  - Sonraki her adım (E.5B ve ötesi) ayrı kullanıcı onayı ister.
  - Geçmiş: 2026-10-31'de taslak olarak yazıldı; E.0 ön kapısı (D-1…D-10) 2026-10-31'de, mimari yönü 2026-12-07'de kullanıcı tarafından onaylandı. "Onay bekliyor" ifadeleri bu tarihten sonra geçerli değildir.
- **Karar türü:** Teknik uygulama yöntemi (PoC)
- **İlgili belgeler:** [P1.E planı](../plans/p1e-proposal.md), [ADR-0001](0001-kindora-kullanim-kilidi-ana-kontrol.md), [ADR-0012](0012-mevcut-windows-hesabinda-calisma.md), [ADR-0014](0014-yerel-kullanim-suresi-motoru.md), [ADR-0015](0015-bagimsiz-session-helper-ve-oturum-acilisi.md), [T0-A](../feasibility/T0-A-kindora-lock.md)

## 1. Bağlam

- P1.E, ADR-0001'deki Kindora kullanım kısıtlamasının yerel ve ölçüm odaklı ilk sürümüdür.
- Kapsam kararları K-1…K-10 verildi (2026-10-31).
- Bu ADR, uygulamaya başlamadan önce güvenlik ve kabul ön kapısını (E.0) tanımlar:
  - durum modeli ve zaman modeli
  - fail-open matrisi
  - kurtarma yolları
  - tehdit modeli
  - test ve kabul planı

## 2. Kararlar (2026-10-31 taslağı; 2026-12-07'de kabul edildi)

| No | Karar |
|---|---|
| D-1 | **Masaüstü köprüsü yalnız durumu okur;** kısıtlama ekranı oluşturmaz. Ekranın tek kaynağı arka plan helper'ıdır. |
| D-2 | **Kısıtlama durumu ve görünür ekran bağımsızdır.** Durum agent'ta (LocalService) ve SQLite'tadır. Ekran helper'da yalnız durumu gösterir; ekranın kapanması durumu değiştirmez. |
| D-3 | Süre **varsayılan 10 dk**, **mutlak üst sınır 30 dk**. Daha uzun istek reddedilir (kısaltılmaz). |
| D-4 | Kısıtlama **yalnız DEV denetim dosyasıyla** etkinleştirilir. IPC'de, masaüstünde veya helper'da etkinleştirme yolu yok. Limit dolunca otomatik kısıtlama varsayılan kapalı (DEV politika bayrağı). |
| D-5 | **Agent kaybında ekran fail-open:** helper agent'tan geçerli durum alamazsa (bağlantı yok, yanıt eskidi, hata) en geç **10 sn** içinde ekranı kaldırır. |
| D-6 | **Zaman modeli** (§3): süre monoton saatle tüketilir; yeniden başlatmada duvar saatine dayalı mutlak bitiş tavanı uzatılamaz. |
| D-7 | **Saat sapması eşiği 60 sn (başlangıç).** Aşılırsa kısıtlama serbest bırakılır (fail-open). Değer Lenovo ölçümüyle gözden geçirilir. |
| D-8 | Kurtarma yolları bağımsızlık ve kalıcılığa göre sınıflandırılır (§5). **R-5 (helper sonlandırma) tek başına kalıcı kurtarma sayılmaz.** |
| D-9 | SQLite **v1 → v2** yalnız tablo ekler. v1 tablolarına dokunulmaz. Eski sürüme dönüş veri silmez (§6). |
| D-10 | Klavye kancası, LocalSystem, Windows oturum kilidi, program sonlandırma ve ağ kesme **yok** (K-5, ADR-0001, ADR-0012). |

## 3. Zaman modeli (D-6, D-7)

**Kayıtlı alanlar** (SQLite `restriction_state`, tek satır):

| Alan | Anlamı |
|---|---|
| `active` | Kısıtlama geçerli mi |
| `reason` | Neden: `dev_file` veya `daily_limit` |
| `requested_secs` | İstenen süre; ≤ 1800 |
| `consumed_ms` | Tüketilen süre; monoton saatle biriktirilir, flush'ta yazılır |
| `applied_wall_ms` | Uygulandığı duvar saati |
| `hard_deadline_wall_ms` | `applied_wall_ms + requested_secs` — **asla artmaz** |
| `dev_version` | Uygulayan DEV dosyası sürümü |

**Kurallar:**

1. **Çalışırken:** Kalan süre `requested − consumed` ile hesaplanır. `consumed` yalnız monoton saatle ilerler; duvar saati değişimi süreyi uzatamaz.
2. **Uyku:** Monoton saatin uykuda ilerleyip ilerlemediği belirsizdir (ADR-0014 bilinmeyeni). Bu yüzden uyanmada duvar saati de denetlenir: `now_wall ≥ hard_deadline_wall_ms` ise kısıtlama serbest bırakılır.
   - Uyku süresi kısıtlamayı **kısaltabilir**, hiçbir zaman **uzatamaz**.
3. **Yeniden başlatma ve oturum kapanışı:** Yükleme sırasında kısıtlama yalnız şu koşulların **hepsi** sağlanırsa sürer:
   - `applied_wall_ms ≤ now_wall < hard_deadline_wall_ms`
   - `consumed_ms < requested_secs × 1000`
   - kayıt tutarlı
   - Kalan süre `min(requested − consumed, hard_deadline − now_wall)` olur.
   - Aksi halde `FREE` (`reason=restart_expired` / `restart_inconsistent`).
4. **Saat sapması (D-7):** Her döngüde `|Δwall − Δmono| > 60 sn` ise `FREE` (`reason=clock_changed`). P1.C `CLOCK_JUMP` ile aynı ölçüdür.
   - **Analiz [Çıkarım; Lenovo'da ölçülecek]:**
     - Normal NTP düzeltmeleri saniye altı ya da birkaç saniyedir; eşiği aşmaz.
     - Yaz saati ve saat dilimi değişimi UTC'yi değiştirmez. Model UTC ms kullanır; yanlış serbest bırakma beklenmez.
     - Uyku/uyanma: uyanmada monoton saat ilerlemediyse büyük sapma görülür ve kısıtlama serbest kalır. Bu güvenli yöndür; uyku sonrası kısıtlamanın kalkması kabul edilmiş bir PoC davranışıdır.
     - Bilerek saat değiştirmek yönetici yetkisi ister ve serbest bırakma ile sonuçlanır (fail-open).
5. **Duvar saati geri gitti** (`now_wall < applied_wall_ms`) → `FREE` (`reason=clock_backwards`).

## 4. Fail-open matrisi

| Olay | Durum | Ekran | Olay kaydı |
|---|---|---|---|
| Süre doldu (monoton) | `FREE` | Kalkar (≤ 5 sn hedef) | `RESTRICTION_RELEASED reason=expired` |
| DEV `release` / dosya silindi | `FREE` | Kalkar | `reason=dev_release` |
| Bozuk veya ACL'i beklenmeyen DEV dosyası | Değişmez; uygulama **reddedilir**; etkin kısıtlama varsa `FREE` | — / kalkar | `RESTRICTION_DEV_REJECTED` |
| Saat sapması > 60 sn | `FREE` | Kalkar | `reason=clock_changed` |
| Duvar saati geri gitti | `FREE` | Kalkar | `reason=clock_backwards` |
| Servis çöktü veya durduruldu | Kayıt kalır | Agent yok → **≤ 10 sn'de kalkar** (D-5) | Helper günlüğü; servis açılınca `AGENT_RESTARTED_DURING_RESTRICTION` |
| Bozuk SQLite / kurtarma / bellek içi çalışma | `FREE` | Kalkar | `reason=storage_recovered` |
| Yeniden başlatma | §3 kural 3 | Oturum açılınca yeniden oluşturulur (ölçülür) | `reason=restart_*` |
| Oturum kapanışı | §3 kural 3 | Yeni oturumda yeniden oluşturulur | `reason=logoff_*` |
| Uyku/uyanma | §3 kural 2 | Uyanınca yeniden çizilir veya kalkar | `reason=resume_expired` |
| Konsol oturumu değişti | Sürer (cihaz düzeyi) | Yalnız etkin konsol oturumunun helper'ı | `SURFACE_SESSION_CHANGED` |
| Kaldırma betiği | Önce `FREE` | Kalkar | `reason=uninstall` |
| Agent iç hatası / bilinmeyen durum | `FREE` | Kalkar | `reason=fail_open` |
| Helper sonlandırıldı | **Değişmez** | Yok; görev en çok 5 dk'da yeniden oluşturur (ölçülür) | `SURFACE_LOST` / `SURFACE_RESTORED` |

**Değişmez kural:** Hiçbir yol 30 dk'yı veya `hard_deadline_wall_ms`'i aşan kısıtlama üretmez.

## 5. Kurtarma yolları — sınıflandırma (D-8)

| # | Yol | Kim | Bağımsız mı? | Kalıcı mı? | Not |
|---|---|---|---|---|---|
| R-1 | DEV `release` dosyası (yardımcı betik) | Yönetici | Agent çalışıyorsa evet | **Evet** (durum `FREE` yazılır) | Agent çalışmıyorsa etkisi açılışta |
| R-2 | Süre dolması (≤ 30 dk) | Otomatik | Evet (kullanıcı eylemi yok) | **Evet** | Mutlak tavan duvar saatine bağlı |
| R-3 | Servisi durdurmak (`sc.exe stop`) | Yönetici | Evet | **Hayır** — ekran kalkar ama durum kalır; servis yeniden başlarsa §3 kural 3 uygulanır | Kalıcılık için R-1/R-2/R-4 ile birlikte |
| R-4 | Kaldırma betiği (önce `FREE`, sonra P1.D sırası) | Yönetici | Evet | **Evet** | Veri korunur |
| R-5 | Helper'ı sonlandırmak | Kullanıcı / yönetici | Evet | **Hayır** — durum değişmez; görev ekranı en çok 5 dk'da geri getirir | **Tek başına kurtarma sayılmaz** |
| R-6 | Güvenli Mod (servis ve görev başlamaz) | Yönetici | Evet | Oturum boyunca; kalıcılık için R-4 | Belge; Lenovo'da isteğe bağlı |

- **Kalıcı ve bağımsız kurtarma:** R-1, R-2, R-4.
- **Geçici:** R-3, R-5, R-6.
- Hiçbiri Windows parolası, oturum kilidi veya ağ gerektirmez.
- **Kabul ölçütü:** her kalıcı yol (R-1, R-2, R-4) CI'da ve Lenovo'da en az bir kez doğrulanmalıdır. Biri başarısız olursa P1.E **FAIL**.

## 6. SQLite v1 → v2 ve geri dönüş (D-9)

- **Migration:** tek transaction'dır ve yalnız `CREATE TABLE restriction_state` ile `PRAGMA user_version = 2` yapar. v1 tablolarına (`daily_usage`, `usage_segments`, `policy_state`, `break_state`, `lifecycle_events`) dokunulmaz. Hata olursa transaction geri alınır; v1 kalır.
- **Doğrulama testi:**
  - P1.D sürümüyle üretilmiş v1 fixture'ı kullanılır.
  - Migration öncesi ve sonrası bütün v1 tablolarının satır sayısı ve içerik özeti (sıralı satırların karması) eşit olmalıdır.
  - Migration ortasında hata benzetimi → dosya v1 ve özet aynı kalır.
- **Eski sürüme dönüş:**
  - P1.D kodu `user_version=2`'yi "daha yeni şema" sayar ve P1.C kuralıyla **bellek içi** çalışır. Dosyaya dokunmaz, veri silinmez.
  - Ödünleşim: o sürede ölçüm kalıcı olmaz.
  - Testi: P1.D sürümü v2 dosyayı açar → `persistent=false`, dosya karması değişmez.
- **v2 → v1 geri migration yok.** Gerekirse yönetici P1.E'ye geri döner; veri v2 dosyasında korunmuştur.

## 7. Tehdit modeli

**Aktörler:**

- Çocuk: mevcut hesap; Lenovo'da yönetici olabilir
- Yönetici
- Aynı oturumdaki herhangi bir süreç
- Hata (yazılım veya ortam)

| Tehdit | Beklenen | Garanti |
|---|---|---|
| Alt+Tab, Win+Tab, Win+D, Win | Ekran öne gelmeyi dener; süreler ölçülür | Yok [PoC gerekli] |
| Helper'ı sonlandırma | Durum değişmez; olay; ekran ≤ 5 dk'da geri gelir | Tespit evet, önleme hayır |
| Masaüstünü kapatma | Etkisiz (D-1) | — |
| Sahte uygulama/kaldırma IPC'si | IPC'de yazma komutu yok; mevcut yetkilendirme | Tasarım |
| DEV dosyasını standart kullanıcının yazması | ACL reddeder; agent ACL'i doğrular ve reddeder | Test edilir |
| Yönetici: dosya, servis, görev, saat | Yetkili yol veya fail-open | Önlenemez (ADR-0012) |
| Saat ileri/geri | Süre uzamaz; sapmada `FREE` | Tasarım |
| Kurtarılamaz kilit | 30 dk tavan + fail-open + R-1/R-2/R-4 | Tasarım; test edilir |
| Tam ekran oyun | Görünmeyebilir; oyun kapatılmaz | Yok |
| Ekranın girdi okuması | Ekran girdi okumaz, kaydetmez; kanca yok | Tasarım |

**Kesin sınırlar:**

- Ctrl+Alt+Del ve güvenli masaüstü engellenmez.
- Windows parolası yok.
- Keylogger veya ekran kaydı yok.
- Tam ekran güvenlik garantisi değildir.
- Ekranın veya sürecin kapatılabilmesi "geçilmez engel" olarak sunulmaz.

## 8. Kesin kabul kriterleri (P1.E PoC)

**CI ile doğrulanacaklar (hepsi PASS olmalı):**

- **C-1:** Kısıtlama yalnız DEV dosyasıyla uygulanır. Bozuk dosya, eski sürüm, bilinmeyen alan veya > 30 dk reddedilir.
- **C-2:** ACL:
  - Düşük yetkili belirteçle DEV dosyası yazılamaz.
  - Yazılabilir ACL'li veya kurulum klasörü dışındaki dosya reddedilir.
- **C-3:** Süre dolması (kısaltılmış DEV süresiyle) → `FREE`, ekran ≤ 5 sn'de kalkar.
- **C-4:** §4 matrisinin her satırı birim/benzetim testiyle doğrulanır. Saat, uyku ve yeniden başlatma satırları benzetim saatiyle test edilir.
- **C-5:** Servis durdurulunca ekran ≤ 10 sn'de kalkar (D-5).
- **C-6:** Servis yeniden başlatmada §3 kural 3; mutlak tavan aşılmaz.
- **C-7:** R-1, R-2 ve R-4 çalışır; kaldırma kısıtlama sırasında cihazı serbest bırakır, `1060` döner, veri korunur.
- **C-8:** v1 → v2 kayıpsız; eski sürüm v2 dosyayı bozmaz (§6).
- **C-9:** Helper sonlandırma → görevle ekranın yeniden oluşması; olay 107 kanıtıyla, süre ölçülür (PASS/FAIL değil).
- **C-10:** P1.A–P1.D ve P1.E.1 regresyonu PASS.

**Lenovo ile doğrulanacaklar (mevcut hesap; yöneticiyse etiketlenir):**

- E-01 … E-12 ([plan §10](../plans/p1e-proposal.md)).
- Geçme ölçütü: E-01, E-07, E-08 ve E-10 (kalıcı kurtarma yolları) **PASS** zorunludur. E-02, E-03 ve E-09 ölçüm kaydıdır.
- Hiçbir senaryoda cihaz 30 dk'dan uzun kısıtlı kalmaz.

## 9. Windows CI test planı (`windows-p1e`)

1. P1.A–P1.D iş akışları ve P1.E.1 konsol kapanışı testi.
2. LocalService + paket betikleri:
   - DEV dosyasıyla uygula → `GET_RESTRICTION` → ekran penceresi (`EnumWindows`, topmost, monitör kaplaması)
   - R-1 ile kaldır.
3. Kısaltılmış süre (ör. 60 sn) → otomatik serbest bırakma.
4. `sc.exe stop` → ekran ≤ 10 sn'de kalkar → `sc.exe start` → kalan süre kuralı.
5. Bozuk SQLite ve saat sapması benzetimi (DEV tanılama kancası değil; birim testleri ve dosya bozma).
6. ACL: düşük yetkili belirteçle yazma girişimi; ACL'i gevşetilmiş dosyanın reddi.
7. Helper sonlandırma → görev → ekranın yeniden oluşması (olay 107/129).
8. Kısıtlama sırasında kaldırma → `1060`, ekran yok, veri korunur.
9. v1 fixture → v2 migration; P1.D ikilisiyle v2 dosya açma.

**CI'da yapılamayanlar (NOT RUN):** gerçek kısayollar, oturum kapatma, yeniden başlatma, uyku, çoklu monitör, DPI.

## 10. Lenovo kabul planı

- Mevcut Lenovo hesabı kullanılır; yeni hesap gerekmez (K-10).
- Kurulum, P1.D betiklerinin genişletilmiş hâliyle yapılır. Mevcut veritabanı korunur (v2 migration).
- Sıra: E-01 → E-07 → E-08 → E-10 (zorunlu kurtarma yolları), ardından ölçüm senaryoları.
- Her senaryo öncesi kurtarma yolu hatırlatılır. Kısıtlama süresi DEV ile kısa tutulur (2–5 dk).

## 11. Açık kalan mimari kararlar

- **Ekranın yeniden oluşma süresi:** şu an görev aralığına bağlıdır (≤ 5 dk). Kısaltma (ek tetikleyici, kısıtlama sırasında daha kısa aralık) PoC ölçümünden sonra karara bağlanır.
- **Saat sapması eşiği 60 sn:** Lenovo'daki uyku ve NTP gözlemiyle gözden geçirilir.
- **Uyku sonrası kısıtlama:** kalkması (güvenli yön) PoC davranışı olarak kabul edilir. Ürün davranışı ayrı karardır.
- **Nihai ekran teknolojisi** (Tauri/Filiz tasarımı): K-2'ye göre geçicidir.
- **Ebeveyn yetkili kaldırma** (Supabase, P4/P5) ve DEV dosyasının üretimdeki karşılığı.
- **Standart kullanıcı hesabıyla ölçüm** (A-10): mevcut hesap yöneticiyse NOT RUN.

## 12. Sonuçlar ve ödünleşimler

- **Artılar:**
  - Kurtarılamaz kilit riski tasarım düzeyinde sınırlı: 30 dk tavan, fail-open ve üç kalıcı kurtarma yolu.
  - Durum ile ekranın ayrılması, kurcalama ile kurtarmayı birbirinden ayırır.
  - Mevcut yetkilendirme ve ölçüm modeli değişmez.
- **Eksiler:**
  - Fail-open nedeniyle kısıtlama yönetici, saat ve servis müdahalesiyle kolayca kalkar. Bu bilinçli bir PoC tercihidir; ürün güvenlik garantisi değildir.
  - Ekran sonlandırılabilir.
  - Uyku sonrası kısıtlama kalkabilir.

## 13. P1.E.2 uygulama doğrulaması ve zaman modeli açıklamaları (2026-12-07)

**Uygulama:** `crates/restriction` — saf Rust. Platform API'si, ekran, SQLite, IPC ve DEV dosyası yok; hiçbir şey kısıtlamayı kendiliğinden başlatmaz. Agent'a, helper'a veya masaüstüne henüz **bağlanmadı**.

### 13.1 Zaman modeli — uygulanan kurallar

§3 taslağını **daraltır veya netleştirir**; hiçbiri kısıtlamayı uzatmaz.

- **Çalışma dönemi (`ClockEpoch`):** Monoton saat yalnız aynı dönem içinde karşılaştırılır.
  - Dönem kimliğini çağıran verir. Monoton saatin sıfırlanmış olabileceği her durumda (süreç veya işletim sistemi yeniden başlaması) kimlik değişmelidir.
  - Gerçek Windows boot kimliğinin toplanması bu aşamanın kapsamı dışındadır.
- **Aynı dönem:**
  - Süre monoton saatle tüketilir.
  - `|Δduvar − Δmonoton| > 60 sn` → `clock_changed`.
  - Monoton saat geri giderse → `monotonic_regressed`. Sıfırlanmış saat önceki dönemin devamı sayılmaz.
- **Uyku (§3 kural 2 netleştirildi):**
  - İşletim sistemi uyku bildirimi **varsa**: uyku süresi kısıtlamadan düşülür (`max(Δmonoton, Δduvar)`) ve kısıtlama sürebilir. Bildirim, saatin geri alınmasını örtemez.
  - Bildirim **yoksa**: büyük sapma saat değişikliği sayılır ve kısıtlama kalkar.
- **Dönem değişimi (§3 kural 3 netleştirildi):**
  - Yalnız duvar saati kanıtı kalır.
  - Duvar saati başlangıçtan veya son gözlemden önceyse → `clock_backwards`.
  - Değilse aradaki sürenin **tamamı** kısıtlamadan düşülür ve kalan süre `min(istenen − tüketilen, son tarih − şimdi)` olur.
- **Zaman kanıtı eksikse** (duvar saati, monoton saat veya dönem yok):
  - Süren kısıtlama kalkar (`time_evidence_lost`).
  - Yeni kısıtlama başlatılamaz.
- **Taşma:** Bütün aritmetik denetimlidir.
  - Son tarih hesabı taşarsa kısıtlama başlamaz.
  - Tüketim sayacı taşarsa kısıtlama kalkar (`counter_overflow`).
- **Sürerken gelen istekler:**
  - Aynı `request_id` → değişiklik yok.
  - Başka geçerli istek → reddedilir; süren kısıtlama aynen kalır.
  - Geçersiz istek → fail-open (`invalid_request`), §4 "bozuk DEV dosyası" satırıyla uyumlu.

### 13.2 Mutlak süre garantisi — hangi varsayımla geçerli

| Garanti | Koşul |
|---|---|
| Tek uygulama ≤ 1800 sn ister; daha uzunu reddedilir (kısaltılmaz) | Koşulsuz |
| `hard_deadline` uygulandığı anda hesaplanır ve hiçbir geçişte artmaz | Koşulsuz (bellekte). Kayıt dosyasını yeniden yazabilen yönetici hariç; aşağıya bakın. |
| Kısıtlamanın geçerli sayıldığı toplam süre ≤ istenen süre; tekrarlanan istek uzatmaz | Çağıranın verdiği monoton saat ve dönem kimliği doğruysa |
| Zaman kanıtı eksik, tutarsız veya şüpheli → `FREE` | Koşulsuz |
| **Gerçek zamanda en geç `uygulama + istenen süre`** | **Varsayım:** dönem değişirken duvar saati "son gözlemden ileride ama gerçek zamandan geride" bir değere alınmamıştır |

**Varsayımın sınırı:**

- Duvar saati tek başına kapalı kalınan süreyi kanıtlayamaz.
- Yönetici, yeniden başlatma sırasında saati tam bu aralığa alırsa kapalı kalınan süre eksik düşülür.
- Bu durumda bile kalan süre **kayıttaki kalan bütçeyi aşamaz**; kısıtlama büyümez, yalnız gerçek zamanda daha geç biter.
- Kapalıyken zaten kimse kısıtlanmaz; agent çalışmıyorken ekran fail-open'dır (D-5).

**Varsayım kabul edilmezse:**

- `RestrictionPolicy::resume_across_epoch = false` seçilir: dönem değişince kısıtlama **her zaman** kalkar (`epoch_changed`).
- Varsayılan, §3 kural 3 gereği `true`'dur. Hangisinin ürün varsayılanı olacağı açık karardır (§13.5).

**Kapsam dışı tehdit:** Kayıt dosyasını kendi içinde tutarlı biçimde yeniden yazabilen (yönetici) biri yeni bir kısıtlama kaydı üretebilir.

- Böyle bir kayıt da ≤ 1800 sn ve "şimdiden en çok 30 dk sonra" sınırlarını aşamaz (test edildi).
- Koruma, depolama ACL'idir (E.3/E.4).

### 13.3 Fail-open matrisinin saf modüldeki karşılığı

| §4 satırı | `ReleaseReason` | Test |
|---|---|---|
| Süre doldu | `expired` | s01/s04, s02 |
| DEV `release` | `dev_release` (`ExternalRelease::Admin`) | s17 |
| Bozuk DEV dosyası (sürerken) | `invalid_request` | s05 |
| Saat sapması > 60 sn (ileri/geri) | `clock_changed` | s07, s08, s09 |
| Duvar saati geri gitti | `clock_backwards` | s12 |
| Bozuk SQLite / kurtarma | `storage_recovered` (`ExternalRelease::StorageRecovered`); bozuk kayıt: `invalid_serialized_state`, `inconsistent_state`, `unknown_state_version` | s14, s15, s17 |
| Yeniden başlatma / oturum kapanışı | Devam (`RESTRICTION_RESUMED`) veya `expired` / `hard_deadline` / `clock_backwards` / `epoch_changed` | s10, s11, s13, s19 |
| Uyku/uyanma | Devam veya `expired` / `clock_changed` | s09 |
| Konsol oturumu değişti | Durum değişmez; `SURFACE_SESSION_CHANGED` | s05, s17 |
| Kaldırma betiği | `uninstall` | s17 |
| Agent iç hatası | `fail_open` (`ExternalRelease::InternalError`); iç tutarlılık denetimi | s17 |
| Mutlak son tarih | `hard_deadline` | s06, s13 |
| Zaman kanıtı kaybı (yeni) | `time_evidence_lost` | s20 |
| Sayaç taşması (yeni) | `counter_overflow` | s16 |
| Monoton saat geri gitti (yeni) | `monotonic_regressed` | s19 |

**Saf modülde karşılığı olmayanlar (NOT RUN; sonraki adımlar):**

- Servis çökünce ekranın ≤ 10 sn'de kalkması (D-5; helper ve ekran)
- Helper sonlandırma, `SURFACE_LOST` / `SURFACE_RESTORED`
- DEV dosyası ACL'i
- Gerçek Windows uykusu, yeniden başlatma, oturum kapanışı ve boot kimliği
- SQLite v2

### 13.4 Değişmezlik testleri

Bağımlılıksız, sabit tohumlu sözde rastgele diziler: 600 dizi × 250 adım. İşlemler: uygula (geçerli / geçersiz / tekrar), ilerle, saat oynat, uyku, yeniden yükle, bozuk kayıt, kanıt kaybı, oturum değişimi, serbest bırak.

Her adımda doğrulananlar:

- Kalan süre ≤ istenen ≤ 1800 sn.
- Son tarih aynı kısıtlama boyunca değişmez.
- Tüketim ≥ kısıtlı geçen monoton süre.
- Kanıt yokken kilit kalmaz.

Ayrıca 20.000 bozulmuş kayıt: sonuç ya `FREE` ya da sınırları içinde bir kısıtlamadır.

### 13.5 Açık kararlar (§11'e ek)

- ~~**Dönem değişiminde devam mı, her zaman serbest mi** (`resume_across_epoch` varsayılanı): §13.2.~~ — karara bağlandı: her zaman serbest (§14.1).
- **Dönem kimliğinin Windows'ta nasıl üretileceği** (ör. açılış zamanı / boot sayacı ile süreç kimliği) ve agent'ın monoton saatinin süreç ömrüne mi sistem açılışına mı bağlanacağı: E.3/E.6'da.
- **Uyku bildirimi:** P1.C'de Lenovo'da güç olayı gelmediği gözlendi ([NOTE-008](../solutions.md)). Bildirim gelmezse uyku sonrası kısıtlama kalkar (güvenli yön).

## 14. Zaman güvenliği kararları ve P1.E.3 — SQLite v2 kalıcılığı (2026-12-07)

### 14.1 Kullanıcı kararları (P1.E.3 yetkilendirmesi)

| Karar | İçerik |
|---|---|
| Z-1 | `RestrictionPolicy::resume_across_epoch = false` **varsayılandır**. |
| Z-2 | Dönem değiştiğinde etkin kısıtlama `FREE` olur; neden `epoch_changed` olarak kaydedilir. |
| Z-3 | Dönem kimliği **agent süreç ömrüne** bağlıdır; her agent süreci yeni ve benzersiz bir kimlik kullanır. |
| Z-4 | PID tek başına dönem kimliği sayılmaz (PID'ler yeniden kullanılır). |
| Z-5 | Windows boot kimliği bu aşamada gerekli değildir. |
| Z-6 | Agent entegrasyonu sonraki aşamadır; E.3 Windows süreç/servis davranışını değiştirmez. |

**Bu kararların değiştirdikleri (tarihsel kayıt korunur):**

- §3 kural 3 ve §13.1 "dönem değişimi" maddesi, kısıtlamanın duvar saati kanıtıyla **sürmesini** öngörüyordu (`resume_across_epoch = true`).
  - Gerekçesi şuydu: yeniden başlatma ve oturum kapanışı kısıtlamayı kolayca bitirmesin; kapalı kalınan süre kısıtlamadan düşülerek süre uzatılamasın.
  - Bu tercih §13.2'deki varsayıma dayanıyordu: dönem değişirken duvar saati gerçek zamandan geride bir değere alınmamıştır.
- **Yeni karar** bu varsayımı kabul etmez. Yeniden başlatma, kapalı kalınan süreyi kanıtlanamaz kıldığı için kısıtlamayı bitirir.
- **Sonuç:** §13.2 tablosundaki varsayıma bağlı satır varsayılan politikada **geçersizleşir**. Kısıtlama yalnız tek bir agent süreci boyunca yaşar ve "gerçek zamanda en geç uygulama + istenen süre" garantisi o süreç içinde koşulsuzdur (monoton saat).
- **Ödünleşim:** agent yeniden başlatması, çökmesi, oturum kapanışı sonrası agent yeniden başlaması ve Windows yeniden başlatması kısıtlamayı kaldırır.
  - §4 matrisindeki "Yeniden başlatma" ve "Oturum kapanışı" satırlarının sonucu artık her zaman `FREE` (`reason=epoch_changed`).
  - §8 C-6 ("Servis yeniden başlatmada §3 kural 3") buna göre okunur: servis yeniden başlayınca kısıtlama **kalkar**.
  - Plan §10 E-05/E-06 beklentisi de "kısıtlama kalkar" olur.
- `resume_across_epoch = true` kodda **açıkça seçilebilir** bir seçenek olarak kalır ve testlidir; varsayılan değildir ve hiçbir yerde kullanılmaz.

**Dönem kimliğinin üretimi (entegrasyona bırakıldı):** her agent sürecinin başlangıcında bir kez üretilen, öngörülmesi gerekmeyen ama **tekrar etmeyen** 64 bit bir değer.

- Örnek kaynaklar: işletim sistemi rastgele sayısı; ya da süreç başlangıç zamanı + PID + sayaç birleşimi.
- E.3 testleri yalnız sahte kimlikler kullanır.

### 14.2 P1.E.3 uygulaması

- **Konum:** `crates/restriction-store`. Çekirdek (`crates/restriction`) SQLite'a bağımlı değildir; adaptör çekirdeğe ve `rusqlite`'a bağımlıdır.
- **Agent bu adaptörü kullanmıyor.** Agent deposu (`crates/screen-time/src/store.rs`) şema v1'de ve değişmedi. Gerçek cihazda hiçbir veritabanı v2'ye yükselmez; hiçbir kısıtlama etkinleşmez.
- **Şema v2:** yalnız yeni tablo eklenir; v1 tablolarına dokunulmaz.

  ```sql
  CREATE TABLE restriction_state (
      id INTEGER PRIMARY KEY CHECK (id = 1),
      state_version INTEGER NOT NULL,
      state_json TEXT NOT NULL CHECK (length(state_json) BETWEEN 1 AND 4096),
      updated_wall_ms INTEGER NOT NULL
  );
  ```

- **Geçiş:** tek `BEGIN IMMEDIATE` transaction'ı. Adımlar:
  1. `user_version` denetimi.
  2. Beş v1 tablosunun varlığı.
  3. `CREATE TABLE`.
  4. `PRAGMA user_version = 2`.
  5. Commit.

  Herhangi bir hata her şeyi geri alır.

  | Başlangıç sürümü | Sonuç |
  |---|---|
  | v2 | Değişiklik yok (idempotent) |
  | v0 | Reddedilir; dosyaya yazılmaz |
  | v3+ | Reddedilir; dosyaya yazılmaz |
- **Arayüz:** `RestrictionStore::{schema_version, migrate, load, save, clear}`.
  - `save` tek satırı atomik olarak değiştirir (upsert, tek transaction).
  - `clear` tekrarlanabilir.
  - `load` içeriği yorumlamaz; doğrulama çekirdektedir.
- **Güvenli hata davranışı (`PersistedMachine`):**

  | Durum | Davranış |
  |---|---|
  | Bozuk, eksik, tutarsız veya sürümü bilinmeyen kayıt | `FREE`; kayıt silinir |
  | Yeni dönemde yüklenen etkin kayıt | `FREE` (`epoch_changed`); kayıt silinir. Silinemese bile sonraki her yükleme yine `FREE` verir. |
  | Kısıtlama uygulanırken kayıt yazılamadı | Kısıtlama hemen kalkar (`storage_recovered`); kalıcı olmayan kısıtlama sürdürülmez. |
  | Serbest bırakma yazılamadı | Bellekteki `FREE` yetkilidir. Kayıt "kirli" işaretlenir ve sonraki her işlemde yeniden denenir. Süreç bu hâlde çökerse yeni dönem kaydı yine `FREE` yapar. |
  | Depo okunamıyor veya bilinmeyen yeni şema | `FREE`; dosyaya yazılmaz. |

  Hiçbir kalıcılık hatası eski etkin durumu geri getiremez.
- **Eski sürüme dönüş:** v2 → v1 geçişi yoktur.
  - P1.C/P1.D depo kodu v2 dosyayı "daha yeni şema" olarak görür ve bellek içi çalışır; dosyayı değiştirmez, kenara almaz.
  - **Etkisi:** eski sürüm çalıştığı sürece geçmiş kullanım süresini **göremez** ve yeni süreyi **kalıcı yazmaz**. O günün sayacı sıfırdan başlar ve süreç bitince kaybolur. Veri dosyada korunur; yeni sürüme dönünce yeniden görünür.

### 14.3 Doğrulama

- Test listesi ve sonuçlar: [TASK-010](../tasks.md).
- **v1 örnek veritabanı:** `crates/restriction-store/tests/fixtures/p1d_v1.sql`.
  - Şeması gerçek depo kodunun oluşturduğu şemayla karşılaştırılarak doğrulanır.
  - Veriler sentetiktir; gerçek kullanım kaydı içermez.
- **Kayıpsızlık kanıtı:** geçiş öncesi ve sonrası bütün v1 tablolarının satır satır dökümü ve içerik karması eşit; `PRAGMA integrity_check` temiz.
- **Eski sürüm:**
  - Depo kodu düzeyinde: dosya baytları geçişten sonra eski sürüm açıp yazmaya çalıştıktan sonra da aynı.
  - Windows CI'da **yayımlanmış `p1d-windows-test.1` ikilisiyle** ayrıca denenir (`ci/p1e3-old-binary-v2.ps1`).
- **NOT RUN:**
  - Gerçek Lenovo veritabanı üzerinde geçiş. Agent adaptörü kullanmadığı için yapılmadı; entegrasyon aşamasında, yedek alınarak yapılmalıdır.
  - Güç kesintisi sırasında geçiş (SQLite transaction garantisine dayanır; ayrıca sınanmadı).
  - DEV dosyası, ekran, IPC.

### 14.4 Açık kararlar

- Agent entegrasyonunda dönem kimliğinin kesin kaynağı (§14.1).
- Gerçek veritabanı v2'ye yükseltilmeden önce yedek alınması ve geri dönüş prosedürü (eski sürüm v2'de kalıcı çalışmadığı için).
- Agent deposunun v2'ye geçtiği sürümde eski sürüme dönüşün kullanıcıya nasıl duyurulacağı.

## 15. P1.E.4 — DEV denetim dosyası: ayrıştırma ve Windows dosya güveni (2026-12-08)

Kod: `crates/restriction-control`. **Agent bu crate'i kullanmaz.** Dosyayı izleyen döngü, IPC komutu, ekran ve otomatik etkinleştirme yoktur; doğrulanmış isteğin durum makinesine verilmesi yalnız testlerde gösterilir.

### 15.1 Dosya şeması (`kindora-dev-restriction.json`, biçim sürümü 1)

| Alan | Tür | Zorunlu | Kural |
|---|---|---|---|
| `kind` | metin | evet | Tam olarak `kindora-dev-restriction` (başka Kindora dosyalarıyla karışmasın) |
| `dev_only` | mantıksal | evet | `true` olmalı (DEV işareti) |
| `version` | tamsayı | evet | `1`; diğer alanlardan **önce** denetlenir |
| `action` | metin | evet | `apply` veya `release` |
| `request_id` | tamsayı | evet | `1 … 2^64−1`; isteğin benzersiz kimliği |
| `duration_secs` | tamsayı | hayır | Yalnız `apply`: yoksa 600; `1 … 1800`. `release` isteğinde bulunamaz |

- Başka alan yoktur. Dosyada gizli anahtar, parola veya çocuğa ait veri **bulunmaz**; güven dosyanın içeriğinden değil, konumundan ve Windows izinlerinden gelir.
- Örnek: `{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"apply","request_id":42,"duration_secs":300}`

### 15.2 Ayrıştırma kuralları

- Boyut sınırı 1024 bayt (ayrıştırmadan önce); geçerli UTF-8 (BOM kabul edilir); tek bir JSON nesnesi; nesneden sonra artık veri yok.
- **Yinelenen anahtar reddedilir** (kaçışla yazılmış aynı anahtar dahil): "ilk mi son mu geçerli" belirsizliği kalmaz.
- Bilinmeyen alan, eksik zorunlu alan, yanlış tür, bilinmeyen sürüm ve bilinmeyen işlem reddedilir.
- Süre yalnız tamsayıdır (`600.0`, `6e2`, metin reddedilir); `≤ 0` ve `> 1800` reddedilir, **kısaltılarak kabul edilmez**; `i64`/`u64` taşan değerler reddedilir.
- Her hata sabit, makine tarafından ayrıştırılabilir bir koda sahiptir (`ControlError::code`, `FileError::code`, `SecurityRejection::code`).
- Geçersiz dosya durum makinesine **istek olarak hiç ulaşmaz**: kısıtlama başlatamaz ve süren kısıtlamayı uzatamaz. Agent entegrasyonunda (§16.5) §4 matrisi uygulanır: geçersiz veya güvensiz dosya, etkin kısıtlamayı **kaldırır**.

### 15.3 Windows dosya güveni modeli

Karar **izin listesidir** ve görünen adlara değil **SID'lere ve erişim maskelerine** dayanır:

- **Güvenilen sahipler:** SYSTEM (`S-1-5-18`), Administrators (`S-1-5-32-544`), TrustedInstaller.
- **Yazma türü hak taşıyabilenler:** yukarıdakiler + CREATOR OWNER + OWNER RIGHTS.
- **Yazma türü haklar:** veri yazma/ekleme, EA ve öznitelik yazma, alt öğe silme, `DELETE`, `WRITE_DAC`, `WRITE_OWNER`, `GENERIC_WRITE`, `GENERIC_ALL`.
- Listede olmayan **herhangi** bir SID (Users, Everyone, Authenticated Users, tek bir kullanıcı, **LocalService dahil**) bu haklardan birini taşıyorsa ret.
- NULL DACL → ret. Tanınmayan ACE türü → ret. Yalnız devralınan (inherit-only) ACE nesnenin kendisine uygulanmaz. Engelleme ACE'leri erişimi yalnız daraltır, yok sayılır.
- Hem **dosya** hem **içinde bulunduğu klasör** aynı kuralla değerlendirilir (klasöre yazabilen, dosyayı silip yenisini koyabilir).

Denetim sırası (`windows::open_validated`); hepsi **açık tanıtıcı** üzerindedir, yol metni yalnız açmak için kullanılır:

1. Beklenen klasör çağıranın **kendi bildiği** yoldur (agent için kendi çalıştırılabilir dosyasının klasörü); dosyadan, ortamdan veya IPC'den alınmaz. Mutlak sürücü yolu olmalıdır.
2. Klasör, son bileşen izlenmeden (`FILE_FLAG_OPEN_REPARSE_POINT`) ve silme paylaşımı verilmeden açılır.
3. Klasör gerçekten klasördür, yeniden ayrıştırma noktası değildir ve `GetFinalPathNameByHandleW` sonucu beklenen yola eşittir (üst bileşendeki junction / sembolik bağlantı / `..` / 8.3 adı burada reddedilir).
4. Klasörün sahibi ve DACL'i tanıtıcıdan okunur (`GetSecurityInfo`) ve değerlendirilir.
5. Dosya, bağlantı izlenmeden ve **yalnız okuma paylaşımıyla** açılır. Başka bir süreç dosyayı yazmak için açmışsa açılış başarısız olur (`file_busy`).
6. Dosya olağan dosyadır (klasör / yeniden ayrıştırma noktası değil), **tek sabit bağlantılıdır**, sınırdan küçüktür ve gerçek yolu doğrulanan klasörün içindeki beklenen addır.
7. Dosyanın sahibi ve DACL'i tanıtıcıdan okunur ve değerlendirilir.
8. İçerik **aynı tanıtıcıdan** okunur ve ayrıştırılır.

- **TOCTOU:** tanıtıcılar açık kaldıkça dosya yazılamaz, silinemez, yeniden adlandırılamaz, başka dosyayla değiştirilemez; klasör ve üst klasörü taşınamaz. Doğrulanan nesne ile okunan nesne aynıdır.
- **Güvenlik tanımlayıcısı okunamıyorsa** (veya dosya/klasör açılamıyorsa) sonuç reddir. Dosyanın **olmaması** hata değildir ("istek yok"), ama klasör yine de güvenli olmalıdır.
- **LocalService:** agent hesabının dosyayı okuması için özel izin gerekmez; `Program Files` altındaki varsayılan `Users` oku-çalıştır izni yeterlidir. LocalService'e yazma izni **verilmez** (verilirse dosya reddedilir). P1.D güvenlik modeli (LocalService, helper yetkilendirmesi, IPC) değişmedi.

### 15.4 Sınırlar ve açık riskler

- **Yönetici hesap (ADR-0012):** çocuk hesabı yöneticiyse dosyayı yazabilir, izinleri ve sahipliği değiştirebilir, servisi durdurabilir. Bu koruma yalnız **standart hesabı** engeller; yönetici için tespit bile sağlamaz. "Kapatılamaz" iddiası yoktur.
- **Ayrıcalıklar:** `SeBackupPrivilege` / `SeRestorePrivilege` / `SeTakeOwnershipPrivilege` DACL'i aşar; varsayılan olarak yalnız yöneticilerdedir.
- **Üst klasörlerin DACL'i değerlendirilmez.** Üst klasöre yazabilen biri güvenli klasörü kenara taşıyıp yerine kendi klasörünü koyabilir; bu klasör sahiplik denetiminde reddedilir (standart kullanıcı sahibi SYSTEM/Administrators yapamaz). Kalan risk: yönetici tarafından daha önce yazılmış güvenli bir klasörün **aynen** yerine konması (eski bir isteğin yeniden oynatılması). Kurulum konumu `C:\Program Files\…` olduğu sürece üst klasör zaten korunur; başka konuma kurulum desteklenmez.
- **Yeniden oynatma / eski istek:** çekirdek süresi dolmuş isteğin kimliğini hatırlamaz. Dosya yerinde kalırsa aynı `request_id` süre dolduktan sonra **yeniden uygulanır** (test bunu sabitler). Agent entegrasyonu işlenen son `request_id` değerini kalıcı tutmalıdır (E.5).
- **Sahiplik kurulum gereksinimidir:** klasör ve dosya sahibi güvenilen bir kimlik değilse (ör. dosyayı oluşturan yönetici kullanıcının kendisi) istek **reddedilir** (güvenli yön). Kurulum betiği sahipliği ve DACL'i açıkça ayarlamalıdır (E.8). CI ölçümü: §15.5.
- **Harf büyüklüğü karşılaştırması** basit Unicode küçük harfe çevirmedir; NTFS'in büyük harf tablosuyla birebir aynı değildir. Yanlış eşleşme yalnız ret üretir.
- **Yalnız yerel sürücü yolları** desteklenir; UNC ve `\\?\` önekli beklenen yol reddedilir.

### 15.5 Doğrulama

- **Saf testler (her platform):** ayrıştırma 19, güvenlik kuralları 5, durum makinesiyle bütünleşme 7. Tekrarlanan aynı dosya süreyi uzatmaz; farklı `request_id` süren kısıtlamayı değiştiremez; `release` → `AdminRelease`.
- **Gerçek Windows (GitHub `windows-2022`, yükseltilmiş süreç; gerçek NTFS, gerçek güvenlik tanımlayıcıları):** 12 test + LocalService betiği. Sonuçlar: [TASK-010](../tasks.md).
  - Düşük yetkili erişim, yönetici grubu yalnız-engelleme yapılmış ve ayrıcalıkları atılmış **kısıtlı belirteçle taklit** edilerek gerçek erişim denetiminden geçirildi.
  - LocalService, gerçek bir `NT AUTHORITY\LOCAL SERVICE` süreciyle (Zamanlanmış Görev) sınandı.
- **NOT RUN:**
  - Lenovo'daki gerçek `C:\Program Files\KindoraDev` klasörünün sahipliği ve DACL'i.
  - Ayrı bir **standart Windows hesabıyla** oturum açarak deneme (kısıtlı belirteç taklidi kullanıldı; A-10).
  - Windows Home / Windows 11 istemci sürümü; ReFS, FAT, ağ sürücüsü.
  - Agent entegrasyonu, dosya izleme, gerçek kısıtlama.

### 15.6 E.5 için kalan işler (2026-12-08 itibarıyla; P1.E.5A'da ele alınanlar için §16)

- Agent'ın denetim dosyasını **kendi klasöründen** okuması (yoklama aralığı, `file_busy` ve geçici hatalarda yeniden deneme, hata olayları).
- İşlenen son `request_id` değerinin kalıcı tutulması (yeniden oynatma ve dosya yerinde kaldığında yeniden uygulama).
- `release` dosyasının ve geçersiz dosyanın süren kısıtlamaya etkisinin olay kaydı.
- Çalışma dönemi kimliğinin üretimi ve SQLite v2'ye geçiş (yedek ve geri dönüş prosedürüyle; §14.4).
- `GET_RESTRICTION` salt okunur IPC'si (plan E.5) ve helper ekranı (E.6) bu adımlara bağlıdır.
- Kurulum betiğinin klasör ve dosya sahipliğini / DACL'ini açıkça kurması ve doğrulaması (E.8).

## 16. P1.E.5A — Agent entegrasyonu, tekrar oynatma koruması ve güvenli SQLite etkinleştirmesi (2026-12-08)

Kod: `crates/windows-agent/src/restriction.rs` (çalışma zamanı), `crates/restriction-store` (işaret kaydı, yedek), `crates/screen-time/src/store.rs` (v2 uyumluluğu).

**Bu aşamada `Restricted` yalnız agent'ın iç durumudur.** Pencere, oturum kilidi, girdi müdahalesi, `GET_RESTRICTION` IPC'si ve masaüstü gösterimi yoktur. Durum yalnız olay kayıtlarında ve `restriction_state` satırında görünür.

### 16.1 Tekrar oynatma koruması — karar

İki yaklaşım değerlendirildi:

| | A — Monoton artan istek numarası | B — İşlenmiş istek kayıtları |
|---|---|---|
| Kalıcı veri | Tek sayı: işlenen en büyük `request_id` | Kimlik başına bir satır |
| Kural | `request_id <= işaret` → uygulanmaz | Kimlik listede varsa uygulanmaz |
| Şema etkisi | Mevcut tek satıra sığar | Yeni tablo (şema v3) + saklama/temizleme politikası |
| Atomiklik | İşaret ve durum aynı satırda → tek yazma | İki tablo → transaction tasarımı gerekir |
| Sınırsız büyüme | Yok | Var (temizleme, eski kimliği yeniden geçerli kılabilir) |
| Operatöre yük | Kimlikler **artan** olmalı | Kimlikler yalnız benzersiz olmalı |

**Karar: A.** PoC için en küçük güvenli çözümdür: büyümez, temizleme gerektirmez, eski bir kimliği hiçbir koşulda yeniden geçerli kılmaz ve mevcut tabloya sığar.

- **Kural:** güven denetiminden geçmiş bir isteğin `request_id` değeri kalıcı işaretten **büyük** olmalıdır. Değilse hiçbir şey yapılmaz (`RESTRICTION_REQUEST_REPLAYED`, bir kez kaydedilir).
- **Kapsam:** `apply` ve `release` aynı işareti paylaşır. Eski bir `release` yeni bir kısıtlamayı kaldıramaz; eski bir `apply` yeniden başlatamaz.
- **Tüketim:** kimlik, sonuç ne olursa olsun **bir kez** tüketilir — kabul, çekirdek reddi (ör. sürerken gelen ikinci istek) veya yazma hatası. Reddedilen istek, kısıtlama bitince "sıradaki" olarak uygulanamaz; art arda kısıtlama zinciri kurulamaz.
- **Bağımsızlık:** işaret etkin kısıtlamadan bağımsızdır. Kısıtlama bitince satır **silinmez**; durum serbest olarak yazılır, işaret kalır.
- **Dosyanın silinmesi / yeniden oluşturulması:** işaret dosyaya değil kimliğe bağlıdır; aynı veya daha küçük kimlik yine reddedilir.
- **Operatör kuralı (şema değişmedi, anlam sıkılaştı):** `request_id` her yeni istekte artmalıdır (ör. Unix zamanı). §15.1'deki "benzersiz kimlik" bu aşamadan itibaren "kesin artan kimlik" olarak okunur. Büyük bir kimlik (ör. `2^64−1`) kullanılırsa sonraki bütün istekler reddedilir; kurtarma §16.6.

### 16.2 SQLite kalıcılığı ve şema etkisi

- **SQL şeması değişmedi.** `PRAGMA user_version` 2'dir; tek ek tablo `restriction_state`'tir (P1.E.3). Yeni tablo, yeni sütun veya yeni şema sürümü **yok**.
- **Değişen: satırın kayıt biçimi.** `restriction_state.state_version` 1 → 2. Sürüm 2 bir zarftır:

  ```json
  {"version":2,"last_request_id":42,"state":"{\"version\":1,\"restriction\":null}"}
  ```

  - `state`: çekirdeğin (P1.E.2) katı JSON kaydı, **metin olarak** gömülüdür; çekirdeğin doğrulaması aynen çalışır ve çekirdek kayıt sürümü (1) değişmedi.
  - Zarf katı çözümlenir (bilinmeyen alan, eksik alan, yanlış tür → okunamaz).
- **Uyumluluk etkisi:** sahada şema v2 veritabanı yoktur (agent bugüne kadar adaptörü kullanmadı), dolayısıyla taşınacak sürüm 1 kaydı da yoktur. Sürüm 1 satırı yine de okunur (işaret = kayıttaki kısıtlamanın kimliği). Yayımlanmış P1.D ikilisi v2 dosyada zaten kalıcı çalışmaz (§14.2); bu değişiklik onu etkilemez.
- **Atomiklik:** işaret ve durum **tek satırda, tek `IMMEDIATE` transaction'da** yazılır. Ya ikisi de eski ya ikisi de yenidir.
- **Yazma hatası:**
  - İşaret bellekte yazmadan **önce** yükselir: yazma başarısız olsa da aynı istek bu süreçte bir daha uygulanmaz.
  - Kısıtlama uygulanırken yazılamazsa kısıtlama hemen kalkar (`storage_recovered`); kalıcı olmayan kısıtlama sürdürülmez. Toplam kısıtlı süre uzamaz.
  - Serbest bırakma yazılamazsa bellekteki serbest durum yetkilidir; kayıt sonraki adımlarda yeniden denenir. Diskte kalan etkin kayıt yeni dönemde `epoch_changed` ile kalkar; işaret uygulama anında yazıldığı için oradadır.
- **Okunamayan kayıt:** işaret bilinmez. Hiçbir istek kabul edilmez (`RESTRICTION_REQUEST_REFUSED reason=ledger_unreadable`), kaydın **üzerine yazılmaz**. Güvenli yön: kısıtlama yok. Kurtarma §16.6.
- **Açık nokta (kullanıcı kararı gerektirmedi, bilgi):** kayıt biçimi sürümünün artması SQL şema değişikliği değildir; yine de kalıcı biçim değişikliği olduğu için burada açıkça kaydedildi.

### 16.3 Çalışma dönemi kimliği

- Her agent süreci başlangıçta işletim sisteminin rastgele sayı üretecinden 64 bit alır (Windows: `BCryptGenRandom` + sistem üreteci; Unix geliştirme: `/dev/urandom`). PID, saat veya sayaç kullanılmaz.
- Kimlik süreç ömrü boyunca sabittir; yeniden başlatmada değişir. 0 değeri kullanılmaz.
- Üretilemezse özellik kapalı kalır (`RESTRICTION_DISABLED reason=epoch_unavailable`).
- Varsayılan politika korunur (`resume_across_epoch = false`): yeni süreçte bulunan etkin kayıt `epoch_changed` ile kalkar. **Yeniden başlayan agent önceki kısıtlamayı sürdürmez ve başlangıçta hiçbir zaman kısıtlama uygulamaz.**
- Yeni bir Windows boot kimliği veya ek sistem durumu kullanılmadı.

### 16.4 Etkinleştirme, yedekleme ve geri dönüş

- **Varsayılan kapalı.** Bayrak yokken agent P1.D davranışındadır: denetim dosyası okunmaz, şema değiştirilmez, yedek alınmaz.
- **Bayraklar (DEV/CI; konsol ve servis `binPath`):**
  - `--dev-restriction`: özelliği açar. Veritabanı v2 değilse özellik kapalı kalır (`reason=migration_not_enabled`).
  - `--dev-restriction-migrate`: yalnız birincisiyle; v1 → v2 geçişine izin verir.
- **Geçiş sırası:** şema sürümü doğrulanır → **yedek** → yedek doğrulanır → geçiş (tek transaction, §14.2). Yedek başarısızsa geçiş başlamaz; geçiş başarısızsa özellik kapalı kalır. Her iki durumda kullanım verisi olduğu gibi kalır ve ölçüm sürer.
- **Yedek:** `VACUUM INTO` ile çalışan bağlantının tutarlı anlık görüntüsünden (WAL içeriği dahil) yeni bir veritabanı dosyası: `kindora.db.pre-v2-<zaman>.bak`, veritabanının klasöründe. Düz dosya kopyası kullanılmaz. Doğrulama: `integrity_check`, şema sürümü 1 ve kaynakla **içerik karması eşitliği**. Doğrulanamayan yedek silinir.
- **Kullanım süresi deposu** artık şema v2'yi kalıcı açar (yalnız kendi v1 tablolarını okur/yazar; `restriction_state`'e dokunmaz). v3 ve üstü bilinmez: dosyaya yazılmaz, bellek içi çalışılır. Bayraksız yeni agent v2 dosyada ölçüme kalıcı devam eder.
- **Geri dönüş sınırları:**
  - **Yayımlanmış P1.D ikilisi** (`p1d-windows-test.1`) v2 dosyada bellek içi çalışır: geçmişi görmez, yeni süreyi kalıcı yazmaz, dosyaya dokunmaz (§14.2; CI'da yayımlanmış ikiliyle doğrulanır).
  - P1.D'ye **veriyle** dönmek için: servis durdurulur, `kindora.db` yerine yedek konur (`-wal`/`-shm` dosyaları silinir). Geçişten sonra toplanan kullanım verisi kaybolur.
  - v2 → v1 otomatik geçiş yoktur.
- **Gerçek Lenovo veritabanında geçiş yapılmadı.** Mevcut P1.D kurulum betiği bayrak vermez.

### 16.5 DEV dosyası yoklaması ve fail-open

- **Yol:** yalnız agent'ın kendi çalıştırılabilir dosyasının klasörü. IPC'den, ortamdan veya kullanıcıdan yol alınmaz. Okuma P1.E.4 güven denetimiyle yapılır (§15.3).
- **Aralık:** 5 sn. Dosya meşgulse (yazar henüz kapatmadı) 1 sn arayla en çok 3 kısa deneme, sonra olağan aralık. Hızlı yoklama veya sınırsız yeniden deneme yoktur.
- **Olay kaydı:** aynı sonuç yinelendiğinde yeniden yazılmaz (ret, meşgul, tekrar oynatma bir kez). Ret olayları yalnız **kod** taşır (ör. `file_insecure:writable_by_untrusted`); yol, SID veya dosya içeriği yazılmaz.

| Durum | Kısıtlama yokken | Kısıtlama sürerken | Olay |
|---|---|---|---|
| Dosya yok | Bir şey olmaz | **Kalkar** (§4) | `RESTRICTION_CONTROL_REMOVED` + `RELEASED reason=dev_release` |
| Geçerli, yeni kimlik, `apply` | Uygulanır | Reddedilir (`already_restricted`), kimlik tüketilir | `REQUEST_PROCESSED`, `APPLIED` / `APPLY_REJECTED` |
| Geçerli, yeni kimlik, `release` | Etkisiz, kimlik tüketilir | Kalkar | `RELEASED reason=dev_release` |
| Geçerli, eski kimlik | Bir şey olmaz | Bir şey olmaz | `REQUEST_REPLAYED` (yalnız kısıtlama yokken, bir kez) |
| Bozuk JSON / sınır dışı / güvensiz ACL / bağlantı | Başlatamaz | **Kalkar** (§4) | `RESTRICTION_DEV_REJECTED code=…`, `RELEASED reason=invalid_request` |
| Dosya meşgul | Sınırlı yeniden deneme | Değişmez (geçici; süre zaten sınırlı) | `RESTRICTION_CONTROL_BUSY` |
| Kalıcı depo yok / bozuk veritabanı / v1 (izin yok) / bilinmeyen şema | Özellik kapalı | — | `RESTRICTION_DISABLED reason=…` |
| İşaret kaydı okunamıyor | İstek reddedilir | — | `RESTRICTION_LEDGER_UNREADABLE`, `REQUEST_REFUSED` |
| Süre doldu / saat sapması / saat geri / zaman kanıtı yok | — | Kalkar | `RELEASED reason=expired` / `clock_changed` / … |
| Agent yeniden başladı | Kısıtlama yok | (önceki süreçte) kalkar | `RELEASED reason=epoch_changed` |
| Yazma hatası | Uygulanan kısıtlama hemen kalkar | Serbest durum yetkili | `RELEASED reason=storage_recovered`, `RESTRICTION_STORE_ERROR` |

- Değişmeyenler: varsayılan 600 sn, mutlak sınır 1800 sn; günlük limit dolunca otomatik kısıtlama **yok**; LocalService yetkileri, IPC kimlik doğrulaması ve helper politikası aynı; Windows oturum kilidi, klavye kancası ve girdi müdahalesi yok.

### 16.6 Açık riskler ve kurtarma

- **Yönetici hesap (ADR-0012):** dosyayı, veritabanını, servisi ve bayrakları değiştirebilir; işaret kaydını silebilir. Engellenmez.
- **İşaretin yükselmesi kalıcıdır.** Çok büyük bir `request_id` sonraki istekleri reddettirir; okunamayan kayıt bütün istekleri reddettirir. Her ikisi de güvenli yöndedir (kısıtlama yok). Kurtarma yalnız yönetici eylemidir: servis durdurulup `restriction_state` satırı silinir. Bunun için betik yoktur (E.8).
- **Yazma hatası + yeniden başlatma:** kayıt hiç yazılamadıysa işaret diskte yükselmemiştir; agent yeniden başladıktan sonra aynı dosya **bir kez** uygulanabilir. İlk denemede kısıtlama fiilen sürmediği için toplam süre istenen süreyi aşmaz.
- **Yoklama gecikmesi:** istek en çok ~5 sn sonra görülür; dosyanın kaldırılmasıyla serbest bırakma da aynı gecikmeye tabidir.
- **"Dosya kaldırıldı → kalkar" kuralı** §4 matrisinden gelir ve güvenli yöndedir; ekran aşamasında (E.6) yeniden değerlendirilebilir.
- **Kurulum:** P1.D kurulum betiği sahipliği/DACL'i açıkça kurmaz ve bayrak vermez (E.8). CI'da klasör ve dosya SDDL ile kurulur.
- **Yedek dosyaları** otomatik silinmez (geçiş veritabanı başına bir kez olur).
- **Veritabanını yerinde açmak:** yönetici, LocalService veri klasöründeki veritabanını doğrudan açarsa agent sonraki başlangıçta dosyayı açamayabilir; bu durumda ölçüm bellek içi sürer ve özellik kapalı kalır (güvenli yön). CI'da gözlendi: [NOTE-012](../solutions.md).

### 16.7 Doğrulama

- **macOS + Windows CI (saf ve gerçek SQLite):** `restriction-store/tests/replay.rs` 13 test; `windows-agent/tests/restriction_runtime.rs` 16 test (benzetimli denetim kaynağı ve saat; ikisi gerçek agent iş parçacığıyla). P1.E.3 testleri yeni kayıt biçimine uyarlandı.
- **Windows CI, gerçek `NT AUTHORITY\LocalService` servisi** (`ci/p1e5a-agent-restriction.ps1`): gerçek NTFS ACL'leri, gerçek servis yeniden başlatmaları, gerçek süre dolması. Sonuçlar: [TASK-010](../tasks.md).
- **NOT RUN:** Lenovo; gerçek uyku/yeniden başlatma sırasında kısıtlama; güç kesintisi sırasında yedek/geçiş; ayrı standart hesap; ekran ve IPC (kapsam dışı).

### 16.8 P1.E.5B için hazır olma

> **Güncelleme (2026-12-08):** bu maddeler P1.E.5B'de kararlaştırıldı ve uygulandı; bkz. §17.

- Agent'ta okunabilir bir iç durum var (`RestrictionRuntime::snapshot`: durum, neden, kimlik, kalan süre, son serbest bırakma nedeni). IPC'ye **açılmadı**.
- E.5B'de kararlaştırılacaklar: `GET_RESTRICTION` yanıt şeması, özellik kapalıyken yanıt (`UNAVAILABLE` / kapalı durumu), köprü anlık görüntüsüne eklenmesi ve satır sınırı, helper'ın agent yokken davranışı (E.6 ile).


## 17. P1.E.5B — Salt okunur `GET_RESTRICTION` IPC'si ve köprü tanılaması (2026-12-08)

Kullanıcı onayı: "P1.E.5B geliştirmesine ve OBS-013 test sağlamlaştırmasına onay veriyorum." Kapsam: agent'ın **iç** kısıtlama durumunu güvenilir helper üzerinden **okunabilir** yapmak. Ekran (E.6), kısıtlama uygulayan/kaldıran komut, ebeveyn kimlik doğrulaması ve masaüstü gösterimi (E.7) kapsam dışıdır.

### 17.1 Güvenlik modeli

- **Tek yeni komut: `GET_RESTRICTION`.** Argüman almaz; ek alan taşıyan istek `INVALID_MESSAGE` ile reddedilir. Yazma komutu eklenmedi; `SET_/APPLY_/RELEASE_…` adları `UNKNOWN_COMMAND` döner.
- **Yetkilendirme değişmedi.** Komut, diğerleriyle aynı bağlantı yetkilendirmesinden geçer: etkileşimli oturum, agent klasöründeki `kindora-helper.exe` (ADR-0011/0013). LocalService hesabı, pipe DACL'i ve helper politikası aynıdır. Yetkisiz eş yalnız genel `UNAUTHORIZED` alır; isteği işlenmez.
- **Agent tarafı salt okunurdur.** Çekirdekteki `RestrictionQuery` arayüzünün tek işlemi durumu okumaktır. Sorgu, motor döngüsünün yayımladığı anlık görüntünün kopyasını döndürür; durum makinesine, DEV dosyasına ve veritabanına dokunmaz.
- **Yanıtta bulunmayanlar:** DEV dosyasının içeriği veya yolu, veritabanı yolu, belirteç, SID, tam çalışma dönemi kimliği, ebeveyn/çocuk/cihaz kimliği.
- **Köprü:** masaüstünden kabul edilen tek istek hâlâ `refresh`'tir. Köprü kısıtlama uygulayamaz, kaldıramaz, DEV dosyasını değiştiremez, ekran oluşturamaz.

### 17.2 Yanıt şeması (`Payload::Restriction`, anlık görüntü sürümü 1)

| Alan | Tür | Açıklama |
|---|---|---|
| `snapshot_version` | sayı | `1`. Alan eklemek sürümü değiştirmez; helper bilinmeyen sürümü göstermez. |
| `state` | `DISABLED` / `FREE` / `RESTRICTED` / `UNAVAILABLE` (helper ayrıca `UNSUPPORTED`) | §17.3 |
| `detail` | kod, isteğe bağlı | `DISABLED` / `UNAVAILABLE` nedeni veya ek tanılama (ör. `not_enabled`, `migration_not_enabled`, `engine_not_ready`, `stale_snapshot`, `ledger_unreadable`). |
| `active` | nesne, yalnız `RESTRICTED` | `reason` (ör. `dev_file`), `request_id`, `remaining_ms`, `hard_deadline_ms`. |
| `last_release_reason` | kod, isteğe bağlı | Bu agent çalışma dönemindeki **önceki** serbest bırakmanın nedeni (`expired`, `dev_release`, `epoch_changed`…). Süren kısıtlamanın nedeni değildir. |
| `agent_epoch` | 8 onaltılık hane, isteğe bağlı | Çalışma dönemi kimliğinin yalnız üst 32 biti; agent'ın yeniden başladığını ayırt etmek için. Yetkilendirmede kullanılmaz. |
| `computed_at_ms` | Unix ms | Durumun hesaplandığı an. |

- **Kullanılabilirlik ve durum tek alanda.** "Motor kullanılabilir mi" ile "kısıtlama var mı" ayrı alanlar yerine `state` + `detail` ile verilir: `DISABLED` ve `UNAVAILABLE` kullanılabilirliği, `FREE` ve `RESTRICTED` durumu anlatır. Aynı bilgiyi iki alanda taşımak tutarsız yanıt olasılığı doğururdu.
- **`request_id` gösterilir, yalnız hata ayıklama için.** DEV dosyasındaki yönetici tarafından seçilmiş sayıdır; hangi isteğin sürdüğünü CI ve tanılamada doğrulamayı sağlar. Kişi veya cihaz kimliğiyle ilişkisi yoktur. Ebeveyn istekleri geldiğinde (P1.E sonrası) yeniden değerlendirilir.
- **Kodlar** küçük harf, rakam ve alt çizgiden oluşur, en çok 48 karakterdir; helper buna uymayan yanıtı göstermez.
- **Tutarlılık denetimi (helper):** sürüm 1; `active` yalnız ve her zaman `RESTRICTED` ile; `remaining_ms` 1…1 800 000 (30 dk mutlak sınır); kod ve dönem biçimi. Uymayan yanıt `UNAVAILABLE` olarak sunulur.

### 17.3 Durumlar

| Durum | Anlamı | Kim üretir |
|---|---|---|
| `DISABLED` | Özellik etkin değil: bayrak yok (`not_enabled`) veya etkinleşemedi (`migration_not_enabled`, `backup_failed`, `no_persistent_store`, `epoch_unavailable`…). | Agent |
| `FREE` | Özellik etkin, kısıtlama yok. | Agent |
| `RESTRICTED` | Özellik etkin, kısıtlama var. | Agent |
| `UNAVAILABLE` | Geçici: motor henüz durum yayımlamadı (`engine_not_ready`), anlık görüntü bayat (`stale_snapshot`) veya helper yanıtı kullanamadı (`agent_unavailable`, `invalid_response`, `unexpected_payload`, `retry_pending`…). "Kısıtlama yok" demek **değildir**. | Agent veya helper |
| `UNSUPPORTED` | Agent komutu tanımıyor (`UNKNOWN_COMMAND`; yayımlanmış P1.D ve öncesi). | Yalnız helper |

- **Agent "hazır değil"i hata koduyla değil, `UNAVAILABLE` durumlu geçerli yanıtla bildirir.** Gerekçe: `UNAVAILABLE` hata kodu bağlantının hata bütçesini (5) tüketir; BUG-012'de bu bütçe yeniden bağlanmaya yol açabiliyordu. `GET_RESTRICTION` hiçbir koşulda bütçe tüketmez.
- **Agent yokken** durum yoktur: helper bağlantı hatası verir, köprü `disconnected` bildirir ve anlık görüntü göndermez.

### 17.4 Zaman tutarlılığı

- **Tek anlık görüntü:** motor döngüsü her adımda (1 sn), kısıtlama `tick`'inden **sonra**, aynı zaman örneğiyle durumu yayımlar. Durum, kalan süre ve son tarih aynı andan gelir; süresi dolmuş bir kısıtlama `RESTRICTED` görünmez.
- **Bayat durum sunulmaz:** yayım 5 sn'den eskiyse (döngü takıldı, uykudan yeni dönüldü) yanıt `UNAVAILABLE` / `stale_snapshot` olur.
- **Helper süre üretmez:** kalan süreyi ileri saymaz, önceki yanıtı saklamaz; her köprü döngüsünde (2 sn) agent'a yeniden sorar. Yeniden deneme beklerken `UNAVAILABLE` / `retry_pending` gösterir, son bilinen `RESTRICTED`'i değil.
- **Yeniden başlayan agent:** önceki dönemin kısıtlaması ilk yayımdan önce `epoch_changed` ile kalkar; ilk yayım `FREE` olur. O ana kadar yanıt `UNAVAILABLE`'dır.
- **Sınır:** köprü anlık görüntüsü en çok bir yoklama aralığı (2 sn) ve bir motor adımı (1 sn) eskidir; `computed_at_ms` ve `received_at_ms` bunu görünür kılar. Masaüstü gösterimi (E.7) eski bir anlık görüntüyü güncel saymamalıdır.

### 17.5 Helper ve köprü davranışı

- **Uyumluluk bayrağı ayrıdır.** `UNKNOWN_COMMAND` yalnız kısıtlama sorgusunu ve yalnız o bağlantıda kapatır; kullanım süresi desteğini etkilemez. Yeni bağlantı yeniden sorar. Eski agent'ın hata bütçesinden bağlantı başına bir hata harcanır.
- **`UNAVAILABLE` kalıcı sayılmaz (BUG-012 dersi):** hata kodu olarak gelirse artan beklemeyle (1 → 30 sn) yeniden sorulur; durum olarak gelirse her döngüde sorulur.
- **Bozuk yanıt iki düzeyde ele alınır:** zarf bu isteğe ait değilse (JSON değil, `message_id` uyuşmuyor) akış eşlemesi güvenilmezdir → protokol hatası, bağlantı yenilenir. Zarf doğru ama yük bozuk, bilinmeyen veya tutarsızsa bağlantı korunur ve `UNAVAILABLE` + neden kodu sunulur. Hiçbir bozuk yanıt `FREE`, `RESTRICTED` veya `UNSUPPORTED` olarak gösterilmez.
- **Köprü anlık görüntüsü** isteğe bağlı `restriction` alanı kazandı (agent yanıtı aynen). Eski helper'ın satırında alan yoktur; masaüstü bunu "bilgi yok" sayar. En büyük satır 4096 bayt sınırının altında kalır (testli).
- **Tanılama:** `kindora-helper restriction` tek seferlik sorgu; köprü, durum değiştiğinde `bridge_restriction` satırı yazar (yalnız durum ve kod).
- **Masaüstü arayüzü değiştirilmedi.** Yeni pencere, ekran veya bildirim yok; gösterim E.7'ye bırakıldı.

### 17.6 Protokol uyumluluğu

| Kombinasyon | Beklenen | Doğrulama |
|---|---|---|
| Yeni helper + yeni agent | Agent durumu aynen | Rust uçtan uca + Windows CI |
| Yeni helper + yayımlanmış P1.D agent'ı | `UNSUPPORTED`; kullanım süresi çalışır; hata döngüsü yok | Sahte agent testi + Windows CI (gerçek eski ikili) |
| Eski helper + yeni agent | Eski helper komutu göndermez; değişiklik yok | P1.A–D regresyonu, `windows-bug012` |
| Eski masaüstü + yeni helper | Bilinmeyen alan yok sayılır | Köprü çözümleme testi |
| Özellik kapalı / `FREE` / `RESTRICTED` | `DISABLED` / `FREE` / `RESTRICTED` | Çalışma zamanı testleri + Windows CI |
| Agent hazır değil | `UNAVAILABLE`, aynı bağlantıda düzelir | Başlangıç kapılı uçtan uca test |
| Agent yeniden başladı / bağlantı koptu | Yeniden bağlanır; yeni dönem, `FREE` | Rust uçtan uca + Windows CI |
| Bozuk / beklenmeyen yanıt | `UNAVAILABLE` veya protokol hatası | Sahte agent testleri (Windows CI'da da çalışır) |
| Yetkisiz istemci | `UNAUTHORIZED`, istek işlenmez | Çekirdek testi + Windows CI |

Uyumluluk için IPC güvenlik politikası gevşetilmedi.

### 17.7 Açık riskler

- **Okuma yetkisi helper'la sınırlıdır, kullanıcıyla değil:** oturumdaki kullanıcı güvenilir helper'ı çalıştırıp durumu okuyabilir. Bu amaçlanan davranıştır (ekran aynı bilgiyi gösterecek); durum gizli sayılmaz.
- **`request_id` ve `agent_epoch` tanılama bilgisidir;** ebeveyn istekleri eklendiğinde `request_id`'nin gösterimi yeniden değerlendirilmelidir.
- **Köprü anlık görüntüsü en çok ~3 sn eskidir;** süre gösterecek arayüz bunu hesaba katmalıdır (E.6/E.7).
- **Yönetici hesap** (ADR-0012) agent'ı, helper'ı ve bayrakları değiştirebilir.

### 17.8 Doğrulama

Sonuçlar ve çalıştırma bağlantıları: [TASK-010](../tasks.md). Gerçek Lenovo cihazında çalıştırılmadı (NOT RUN).

## 18. P1.E.6A — Kısıtlama ekranının yaşam döngüsü ve fail-open güvenliği (2026-12-08)

Kullanıcı onayı: "P1.E.6A geliştirmesine onay veriyorum. E.6B tam ekran davranışı ayrı onay gerektirir." Bu aşama ekranın **yaşam döngüsünü** kanıtlar; kullanımı kısıtlayan bir ekran **üretmez**.

> **E.6A'nın tamamlanması, tam ekran kullanım kısıtlamasının güvenli olduğunun kanıtı değildir.** Burada doğrulanan pencere normal boyutlu bir tanılama penceresidir. Tam ekran, çoklu monitör, odak ve kullanıcı kurtarma davranışı E.6B'de ayrı onay ve ayrı kabul ile ele alınır (§18.9).

> **P1.E.6B.0'dan beri (§19)** pencere `activity` sürecinde değil, onun başlattığı ve gözettiği ayrı `kindora-helper surface` sürecinde yaşar. Bu bölümdeki durumlar, fail-open kuralları ve süreç içi watchdog aynen geçerlidir (ekran sürecinin içinde); §18.5'teki "süreç sonlandırma ölçümü de durdurur" ve "süreç tamamen donarsa pencere kalır" sınırları §19 ile değişti.

### 18.1 Kapsam ve sınır

- Pencere: normal boyut (520×300), başlık çubuğu ve kapatma düğmesi var. Tam ekran değil, en üstte değil (`WS_EX_TOPMOST` yok), odak almaz (`WS_EX_NOACTIVATE`, `SW_SHOWNOACTIVATE`).
- Yok: klavye/fare kancası, girdi engelleme, program sonlandırma (helper'ın **kendisi** dışında), Windows oturum kilidi, Ctrl+Alt+Del / Görev Yöneticisi müdahalesi, kullanıcının işini kaybettirecek işlem.
- Yalnız açık DEV/CI bayrağıyla: `kindora-helper activity --dev-restriction-surface`. Bayrak yokken helper P1.D davranışındadır (ekran kodu hiç çalışmaz; CI'da doğrulandı). `bridge` ve tek seferlik komutlar bayrağı reddeder.
- Agent tarafında değişiklik yok; kurulum betikleri bayrağı vermez; Lenovo kurulumuna dokunulmadı.

### 18.2 Mimari

`crates/windows-session/src/surface/`:

- **`mod.rs` (platformdan bağımsız, saat dışarıdan verilir):** `judge` (bir anlık görüntü kanıt mıdır), `Controller` (karar mantığı), `watchdog_action`, pencere metni, `AgentSource` (salt okunur `GET_RESTRICTION` kaynağı).
- **`win32.rs`:** pencere ve üç iş parçacığı.

| İş parçacığı | Görev | Bağımlı olmadığı şey |
|---|---|---|
| Sorgu | Saniyede bir agent'a sorar, sonucu `Controller::observe` ile işler | UI iş parçacığı |
| UI | Win32 ileti döngüsü; 200 ms'lik zamanlayıcıyla `Controller::desired` kararını uygular; kanıtın yaşını **kendisi de** denetler | Sorgu iş parçacığı (takılsa da pencere kalkar) |
| Watchdog | 250 ms'de bir: işletim sistemine göre pencere görünür mü, kanıt ne kadar eski | Hiçbir kilit (yalnız atomikler + `IsWindowVisible`) |

- **IPC hiçbir zaman UI iş parçacığında yapılmaz.** Ekranın agent'a kendi salt okunur bağlantısı vardır; etkinlik raporlayıcısının bağlantısını kullanmaz ve rapor göndermez (tek raporlayıcı kuralı etkilenmez).
- Pencere gerektiğinde **oluşturulur**, gizlenmesi gerektiğinde **yok edilir**; gizli pencere bırakılmaz.
- Ekran agent'a hiçbir şey yazamaz (IPC'de yazma komutu yoktur). Pencerenin açılması, kapanması veya kullanıcının kapatması agent'ın durumunu değiştirmez.

### 18.3 Durumlar

| Durum | Pencere | Anlamı |
|---|---|---|
| `Hidden` | yok | Agent güvenilir biçimde "kısıtlama yok" dedi (`FREE`, `DISABLED`) veya kullanıcı bu kısıtlamanın penceresini kapattı |
| `Visible` | var | Taze, doğrulanmış `RESTRICTED` kanıtı var |
| `Closing` | hâlâ var | Artık gösterilmemeli; UI'ın kapatması bekleniyor (≤ 200 ms) |
| `Unavailable` | yok | Güvenilir durum yok (fail-open); başlangıç durumu da budur |

**Kanıt** = helper'ın tutarlılık denetiminden geçmiş (`validate`), dönem etiketi taşıyan, `computed_at_ms` değeri helper'ın saatine ±5 sn içinde olan `RESTRICTED` yanıtı. Kanıt en çok 4 sn geçerlidir; her sorguda yenilenir. Helper kalan süreyi ileri saymaz: pencere agent'ın son bildirdiği değeri gösterir.

Kullanıcı pencereyi kapatırsa (`WM_CLOSE`): pencere kapanır, aynı kısıtlama (dönem + istek numarası) için yeniden açılmaz; yeni bir kısıtlama yeniden gösterilir. Agent'ın durumu değişmez.

### 18.4 Fail-open kuralları

| # | Kural | Nasıl sağlanır |
|---|---|---|
| 1 | Agent yoksa ekran kalkar | Bağlantı hatası → kanıt silinir |
| 2 | Anlık görüntü bayatsa ekran kalkar | Agent `stale_snapshot` → `UNAVAILABLE`; ayrıca helper `computed_at_ms` farkını (±5 sn) ve kanıt yaşını (4 sn) denetler |
| 3 | Anlık görüntü geçersizse ekran kalkar | Tutarsız yanıt helper'da `UNAVAILABLE`; `judge` yeniden doğrular |
| 4 | `UNAVAILABLE` gelince önceki `RESTRICTED` ile ekran tutulmaz | Güvenilmeyen her gözlem kanıtı **hemen** siler |
| 5 | `UNSUPPORTED` → ekran yok | Güvenilmeyen gözlem |
| 6 | `FREE` / `DISABLED` ekranı kaldırır | Güvenilir "kısıtlama yok" |
| 7 | Süre dolunca ekran kalkar | Agent `FREE` bildirir; helper kendi sayacıyla **uzatmaz** |
| 8 | DEV `release` / dosya kaldırma | Agent `FREE` bildirir |
| 9 | Agent yeniden başlayınca önceki ekran geçersiz | Dönem etiketi değişirse açık pencere önce kapanır; yeni dönemin kısıtlaması ancak sonraki doğrulanmış anlık görüntüyle gösterilir |
| 10 | UI veya sorgu takılırsa ekran kalıcı açık kalmaz | §18.5 |

### 18.5 Watchdog tasarımı ve sınırları

Süre bütçesi (güvenilir durumun kaybından itibaren):

| Aşama | Eşik | Kim |
|---|---|---|
| Kaybın fark edilmesi | ≤ 1 sn (sorgu aralığı); agent donmuşsa son kanıttan 4 sn | Sorgu / UI |
| Pencerenin kapatılması | hemen (≤ 200 ms) veya kanıt 4 sn'yi aşınca | UI |
| Kapatma iletisi | 5,5 sn'dir kanıt yok ve pencere hâlâ görünür | Watchdog (`PostMessage`, bloke olmaz) |
| Süreç sonlandırma | 7 sn'dir kanıt yok ve pencere hâlâ görünür | Watchdog (`TerminateProcess`, çıkış kodu 86) |
| Kabul sınırı | **10 sn** | — |

- **Neden süreç sonlandırma:** UI iş parçacığı ileti işlemiyorsa pencereyi başka iş parçacığından kapatmanın güvenilir yolu yoktur — `ShowWindow`, `DestroyWindow`, `SetWindowPos` pencerenin sahibi iş parçacığının yanıtını ister. Süreç sonlanınca pencereyi işletim sistemi kaldırır. Bu, UI iş parçacığına bağlı olmayan tek kesin yoldur.
- **Watchdog kilit almaz:** UI veya sorgu iş parçacığı bir kilidi tutarak takılsa bile çalışır. Pencerenin görünürlüğünü helper'ın kendi kaydından değil işletim sisteminden okur.
- **Bedeli:** sonlandırma etkinlik raporlamasını da durdurur (ölçüm `UNKNOWN` olur; aktif sayılmaz — güvenli yön). Yeniden başlatma oturum açılışı görevinin denetim aralığına kalır. Bu, E.6B'de ekranın **ayrı bir süreçte** çalıştırılması için gerekçedir (§18.10).
- **Sağlanmayan garantiler (kanıtlanamadığı için ileri sürülmüyor):**
  - Sürecin tamamı donarsa (bütün iş parçacıkları askıda: hata ayıklayıcı, `NtSuspendProcess`, çekirdek düzeyinde takılma) watchdog da çalışmaz. Pencere kalır; Windows ~5 sn sonra onu "Yanıt vermiyor" olarak işaretler ve kullanıcı kapatabilir, taşıyabilir veya Görev Yöneticisi'nden sonlandırabilir. E.6A'da pencere küçük ve en üstte olmadığından bu durum kullanımı engellemez. **Tam ekran bir pencerede aynı durum ciddi olurdu.**
  - Süreç içi bir watchdog, sürecin kendisinden daha güvenilir olamaz. Süreç dışı gözetim (ikinci süreç; agent oturum 0'dan kullanıcı oturumundaki pencereye dokunamaz) E.6B'de değerlendirilmelidir.
  - `TerminateProcess` çağrısının kendisi başarısız olursa (beklenmez) pencere kalır; bu durum sınanmadı.
  - Değerlendirilip kullanılmayanlar: DWM "cloak" (iş parçacığından bağımsız olduğu doğrulanmadı), katmanlı pencere saydamlığı (sahibi iş parçacığına bağlı).

### 18.6 Sorgu davranışı ve ölçümler

- Aralık 1 sn, sabit; sorgu süresi aralıktan düşülür. Bağlantı hatasında yeniden bağlanma 1 → 5 sn artan beklemeyle; beklerken bağlanma denenmez. Yetkisiz yanıtta 30 sn.
- Eski agent (`UNSUPPORTED`): sorgu bir daha gönderilmez; bağlantının yaşadığı 10 döngüde bir `PING` ile denetlenir.
- Kayıt yalnız değerlendirme değiştiğinde ve 30 sn'de bir sayaç satırıyla yazılır.

Windows CI ölçümleri (gerçek LocalService agent'ı, `windows-2022`; [çalıştırma 48042104185](https://github.com/mehmetakarim/Kindora/actions/runs/48042104185)). Tek çalıştırmanın değerleridir; dağılım ölçülmedi.

| Ölçüm | Değer |
|---|---|
| `GET_RESTRICTION` gidiş-dönüş | ort. 0,31 ms, en çok 0,66 ms (60 yanıt) |
| Sorgu sıklığı | 61 sorgu / 60,7 sn = 1,00/sn (agent yeniden başlatmaları ve takılma dahil) |
| Açılma: agent `RESTRICTION_APPLIED` → pencere | 399 ms (önceki turlarda 135–990 ms; sorgu fazına bağlı, ≤ ~1,2 sn beklenir) |
| Kapanma: DEV `release` → pencere yok | 560 ms |
| Kapanma: süre doldu → pencere yok | 797 ms |
| Kapanma: DEV dosyası kaldırıldı → pencere yok | 33 ms |
| Agent durdu → pencere yok | 834 ms (sınır 10 000 ms) |
| Sorgu iş parçacığı takıldı → pencere yok | 4 059 ms (UI, kanıt yaşıyla; watchdog devreye girmedi) |
| UI iş parçacığı takılı + agent durdu → pencere yok | 7 104 ms (watchdog süreç sonlandırdı, çıkış kodu 86) |
| Helper zorla sonlandırıldı → pencere yok | < 20 ms (ölçüm adımı) |
| Helper olağan kapandı → pencere yok | 486 ms |
| Anlık görüntü yaşı (pencere açılırken) | 132–984 ms |
| Helper CPU, pencere açıkken 10 sn | ölçüm çözünürlüğünün altında (< ~16 ms işlemci süresi) |

### 18.7 Açık riskler

- **Süreç donması** (§18.5): pencere kalabilir. E.6A'da zararsız; E.6B'nin ana riski.
- **Watchdog sonlandırması ölçümü de durdurur** (aynı süreç).
- **Kullanıcı pencereyi kapatabilir;** bu bilerek böyledir ve bir güvenlik özelliği değildir. Pencere hiçbir zaman kullanım kısıtlaması sağlamaz (AGENTS.md §5.2).
- **Yönetici hesap** (ADR-0012) helper'ı, bayrağı ve agent'ı değiştirebilir.
- **Tek monitör, %100 ölçek, RDP benzeri CI oturumu:** çoklu monitör, %125/%150 ölçek, gerçek konsol oturumu, oturum kilidi/uyku sırasında pencere — NOT RUN.
- **Metin geçicidir:** nihai Filiz tasarımı uygulanmadı; sistem yazı tipi ve renkleri kullanılır.

### 18.8 Doğrulama

Sonuçlar ve bağlantılar: [TASK-010](../tasks.md). Lenovo'da çalıştırılmadı (NOT RUN).

### 18.9 E.6B için taslak kabul testleri (yalnız taslak; E.6B onaylanmadı)

E.6B, bu pencerenin tam ekran ve en üstte bir sürümünü ele alır. Aşağıdakiler **yazılmış test değil, kabul için gereken test listesidir.**

- **Tam ekran:** her monitörde ayrı pencere; görev çubuğu ve diğer pencerelerin üzerinde; %100/%125/%150 ölçekte taşma ve boşluk yok; çözünürlük ve ölçek değişince yeniden boyutlanma.
- **Çoklu monitör:** kısıtlama sırasında monitör takma/çıkarma; birincil monitör değişimi; farklı ölçekli monitörler; yansıtma/genişletme geçişi.
- **Odak ve üstte kalma:** başka en üstte pencere (Görev Yöneticisi "her zaman üstte", başka tam ekran uygulama, oyun); Alt+Tab, Win+D, Win+Tab, sanal masaüstü değiştirme; odak kaybından sonra davranış. Hiçbiri için "engellenir" iddiası yazılmaz; yalnız ölçülür.
- **Kullanıcı kurtarma (zorunlu, her biri kanıtla):** Ctrl+Alt+Del ve Görev Yöneticisi her zaman erişilebilir; oturum kapatma / kullanıcı değiştirme çalışır; agent durunca ≤ 10 sn'de ekran kalkar; helper donunca ekran kalkar (süreç dışı gözetimle); DEV `release` ve dosya kaldırma; mutlak 30 dk sınırı; yöneticinin belgelenmiş kurtarma adımları.
- **Donma senaryoları:** UI iş parçacığı takılı; sürecin tamamı askıda (`NtSuspendProcess`); helper çökmesi; agent çökmesi; her ikisi birden. Her birinde ekranın kalkma süresi.
- **Oturum olayları:** oturum kilidi, uyku/uyanma, hızlı kullanıcı değiştirme, RDP bağlan/kop, UAC güvenli masaüstü sırasında ve sonrasında.
- **Veri kaybı:** kaydedilmemiş belge açıkken kısıtlama başlar ve biter; hiçbir uygulama kapatılmaz, hiçbir girdi yutulmaz.
- **Erişilebilirlik ve çocuk deneyimi:** cezalandırıcı olmayan metin, azaltılmış hareket, danger rengi yok (AGENTS.md §5.5).
- **Lenovo kabulü:** yukarıdakilerin gerçek cihazda, gerçek konsol oturumunda tekrarı.

### 18.10 E.6B için önerilen güvenli uygulama planı

1. **Ekranı ayrı sürece taşı** (`kindora-helper surface`, `activity` tarafından başlatılır ve gözetlenir): watchdog sonlandırması ölçümü durdurmaz; `activity` süreç dışı gözetmen olur (yanıt vermeyen ekran sürecini sonlandırır). Tek süreçli watchdog içeride kalır (iki katman).
2. **Tam ekrana kademeli geç:** önce tek monitörde, en üstte **olmayan** tam boyutlu pencere; sonra çoklu monitör; en son `WS_EX_TOPMOST`. Her adım ayrı CI ölçümü ve ayrı onay.
3. **Kurtarma yollarını önce kanıtla:** Ctrl+Alt+Del, Görev Yöneticisi, oturum kapatma ve yönetici `release` adımları tam ekran açılmadan önce test edilir; herhangi biri engelleniyorsa tasarım değiştirilir.
4. **Fail-open sürelerini yeniden ölç:** tam ekran pencerede 10 sn sınırı çok uzun olabilir; süreç dışı gözetimle hedef sınır yeniden belirlenir.
5. **Agent tarafında değişiklik gerekirse ayrı karar:** ör. helper'ın ekranı gösterdiğini agent'a bildirmesi (yazma yönü) bu ADR'nin "IPC'de yalnız okuma" kararını değiştirir.
6. **Lenovo'ya ancak** CI kabulünden ve kullanıcı onayından sonra, geri alma adımları belgelenmiş olarak.

## 19. P1.E.6B.0 — Ayrı ekran süreci ve dış gözetmen (2026-12-08)

**Durum:** kodlandı ve Windows CI'da test edildi. Lenovo NOT RUN. Tam ekran, `TOPMOST` ve kullanımı fiilen engelleyen hiçbir davranış **yoktur**; bunlar ayrı kabul kapılarıdır (§19.11).

Bu bölüm §18.10 planının 1. adımını uygular. §18'deki yaşam döngüsü ve fail-open kuralları değişmedi; değişen, pencerenin **hangi süreçte** yaşadığı ve **kimin** gözettiğidir.

### 19.1 Kapsam ve sınır

- Pencere hâlâ §18'deki tanılama penceresidir: 520×300, başlık çubuğu ve kapatma düğmesi var; tam ekran değil, en üstte değil, odak almaz; kanca, girdi engelleme, program sonlandırma, oturum kilidi yok. **Kullanım kısıtlaması sağlamaz.**
- Yalnız açık DEV/CI bayrağıyla çalışır: `kindora-helper activity --dev-restriction-surface`. Bayraksız helper gözetmen başlatmaz, ekran süreci başlatmaz (P1.D davranışı).
- Agent, IPC protokolü, helper yetkilendirmesi, pipe güvenliği ve kurulum betikleri **değişmedi**. Yeni IPC komutu yok.

### 19.2 Süreç mimarisi

```
kindora-agent (LocalService, oturum 0)   ── yetkili durum; pencere/süreç başlatmaz
      ▲ GET_RESTRICTION (salt okunur)            ▲ GET_RESTRICTION (salt okunur)
      │ REPORT_ACTIVITY                          │
kindora-helper activity  ──── başlatır, izler, sonlandırır ───▶  kindora-helper surface
 (kullanıcı oturumu; pencere yok)                                 (kullanıcı oturumu; bir pencere)
```

| | `activity` (gözetmen) | `surface` (ekran süreci) |
|---|---|---|
| Etkinlik raporu | **Tek raporlayıcı** (P1.D kiralaması aynen) | Göndermez |
| Pencere | **Oluşturmaz** | Bir tanılama penceresi |
| Agent bağlantısı | Rapor bağlantısı + gözetmenin salt okunur bağlantısı | Kendi salt okunur bağlantısı |
| Kısıtlama uygulama / kaldırma | Yok | Yok |
| SQLite, DEV dosyası | Dokunmaz | Dokunmaz |
| Ömür | Oturum boyunca | **Bir pencere ömrü**: kısıtlama görünürken yaşar, pencere kapanınca çıkar |

- Yeni EXE yoktur: ekran süreci aynı `kindora-helper.exe`'nin `surface` alt komutudur. Agent'ın helper politikası (etkileşimli oturum + agent klasöründeki `kindora-helper.exe`) **aynen** uygulanır; gevşetilmedi. CI'da agent, ekran sürecinin bağlantısını aynı politikayla kabul etti.
- Ekran süreci yalnız `RESTRICTED` varken vardır. Başlangıçta ve `FREE` / `DISABLED` / güvenilmeyen durumda ne süreç ne pencere bulunur.
- **İki bağımsız kanıt:** gözetmen kendi agent sorgusuyla taze `RESTRICTED` görürse süreç başlatır; ekran süreci pencereyi **kendi** agent sorgusuyla taze `RESTRICTED` görürse gösterir. Biri diğerine durum aktarmaz.
- Süreç içi watchdog (§18.5) ekran sürecinde ikinci katman olarak durur.

### 19.3 Süreç sahipliği ve güvenlik modeli

- **Sahiplik tanıtıcıyladır, PID ile değil.** Gözetmen yalnız kendi başlattığı sürecin tanıtıcısını tutar; sonlandırma bu tanıtıcıyla yapılır. PID ile süreç aranmaz; başka süreç sonlandırılmaz.
- **Job Object:** ekran süreci başlatılır başlatılmaz adsız, devralınmayan, `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` ayarlı bir Job Object'e bağlanır. Tanıtıcı yalnız gözetmendedir; gözetmen süreci hangi yolla biterse bitsin (çökme, sonlandırılma) işletim sistemi ekran sürecini sonlandırır. Bağlanamayan süreç çalıştırılmaz.
- **Ekran süreci üstünü doğrular** (başlangıçta, pencere oluşturmadan önce):
  - Üst süreç kimliği işletim sisteminden okunur (argümandan değil); tanıtıcısı açılır.
  - Üst sürecin exe yolu ekran sürecininkiyle **aynı** olmalı; aynı oturumda olmalı; ekran sürecinden önce oluşturulmuş olmalı (PID yeniden kullanımına karşı); yaşıyor olmalı.
  - Oturum 0'da çalışmaz.
  - Aksi halde pencere oluşturmadan ve agent'a sormadan çıkar (kod 23).
- **Oturum başına tek ekran süreci:** `Local\Kindora.SessionHelper.Surface` adlı mutex (kod 24). İkinci `activity` zaten P1.D mutex'iyle reddedilir; ikinci gözetmen oluşmaz.
- **Yetki:** ekran süreci gözetmenin belirtecini devralır; daha fazlasını kazanmaz (CI'da ikisinin yükseltme düzeyi eşit ölçüldü). LocalService agent pencere veya süreç oluşturmaz; oturum 0 ayrımı korunur.
- **Sınır (ADR-0012):** aynı kullanıcı adına çalışan bir program bu denetimleri aşabilir (aynı kullanıcının süreçleri birbirine tam erişir; üst süreç bilgisi taklit edilebilir). Bunlar yanlışlıkla ve basit yolla kötüye kullanıma karşı önlemdir, **güvenlik sınırı değildir**. Yönetici hesap her şeyi değiştirebilir.

### 19.4 Denetim kanalı

- Kanal, ekran sürecinin `stdin` ve `stdout` borularıdır (adsız; yalnız süreci başlatan gözetmende öbür uçlar var). Adlandırılmış nesne yoktur; başka süreç bağlanamaz.
- **Gözetmen → ekran:** `hello <32 onaltılık>` (bir kez) ve saniyede bir `ping <değer> <sıra>`. Anlamı yalnız "gözetmen yaşıyor"dur.
- **Ekran → gözetmen:** 500 ms'de bir `hb <değer> <sıra> <görünür> <UI yaşı> <kanıt yaşı>`. Yalnız kilitsiz okunan değerler; UI veya sorgu iş parçacığı takılsa da gönderilir.
- **Kanalda pencereyi gösteren, açık tutan veya durum bildiren satır türü yoktur.** Bilinmeyen satır reddedilir. Bu yüzden kanal üzerinden sahte `RESTRICTED` üretilemez ve pencere açık tutulamaz: gösterme kararının tek kaynağı ekran sürecinin kendi agent sorgusudur.
- Gözetmen, el sıkışma değeri eşleşmeyen, biçimi bozuk veya sırası geri giden kalp atışını reddeder ve süreci sonlandırır.

### 19.5 Dış watchdog

Gözetmen 100 ms adımla karar verir; IPC ayrı iş parçacığındadır (agent sorgusu takılsa da ekran süreci izlenir).

| Koşul | Eşik | Eylem |
|---|---|---|
| Gözetmenin son doğrulanmış `RESTRICTED` kanıtı eskidi | 5 sn | Süreci sonlandır (`proof_lost`) |
| Kalp atışı gelmiyor (süreç tamamen donmuş olabilir) | 3 sn | Süreci sonlandır (`heartbeat_lost`) |
| Pencere görünür, UI iş parçacığı yanıt vermiyor | 3 sn | Süreci sonlandır (`ui_stalled`) |
| Kalp atışı bozuk / sahte / sırası geri gitti | hemen | Süreci sonlandır (`bad_heartbeat`) |
| Süreç hiç kalp atışı göndermedi | 5 sn | Süreci sonlandır (`never_started`) |
| Agent dönemi değişti (yeniden başladı) | hemen | Süreci sonlandır (`epoch_changed`) |

- Sağlıklı ekran süreci bunlardan önce kendiliğinden kapanır: kendi kanıtı kaybolunca pencereyi hemen, kanıt 4 sn eskiyince en geç o anda kapatır ve çıkar.
- Sonlandırma **yalnız ekran sürecini** etkiler; `activity` raporlamayı sürdürür (E.6A'daki "watchdog ölçümü de durdurur" bedeli kalktı).
- Güvenilmeyen tek gözlem gözetmenin kanıtını hemen siler; önceki `RESTRICTED` bilgisi yeni kanıt olmadan süreç başlatmak veya yaşatmak için kullanılmaz.

**Ters yön — gözetmenin kendisi sorunluysa:**

| Durum | Ne olur | Mekanizma |
|---|---|---|
| Gözetmen süreci öldü | Ekran süreci hemen sonlanır (donmuş olsa bile) | Job Object |
| Gözetmen kanalı kapattı (normal kapanış) | Ekran süreci çıkar (kod 22) | `stdin` sonu |
| Gözetmen süreci **dondu** (yaşıyor ama çalışmıyor) | Ekran süreci 5 sn sessizlikten sonra kendiliğinden çıkar (kod 22) | `ping` yokluğu |
| Gözetmen **ve** ekran süreci aynı anda dondu | **Pencere kalır.** Hiçbir süreç içi mekanizma çalışamaz | — (sağlanmayan garanti) |

### 19.6 Fail-open kuralları

§18.4 aynen geçerlidir ve artık iki bağımsız yerde uygulanır (ekran sürecinin kendi kararı + gözetmenin sonlandırması): `FREE`, `DISABLED`, `UNAVAILABLE`, `UNSUPPORTED`, bağlantı yok, bayat anlık görüntü, bozuk yanıt, agent yeniden başlatması, süre dolması, DEV `release`, DEV dosyasının kaldırılması. Ekran sürecinin sonlanması, çökmesi veya kullanıcının pencereyi kapatması agent'ın durumunu **değiştirmez**.

Kullanıcı pencereyi kapatırsa (kod 20) aynı kısıtlama için yeni süreç başlatılmaz; kısıtlama bitince bu kayıt silinir.

### 19.7 Yeniden başlatma sınırı

- İki başlatma arası en az 2 sn. 10 sn'den kısa yaşayıp düzensiz biten süreçten sonra bekleme iki katına çıkar (üst sınır 30 sn).
- Her 60 sn'de en çok 6 başlatma. Sürekli hemen çöken süreç yoğun döngüye yol açmaz (benzetimde 10 dakikada ≤ 26 başlatma).

### 19.8 Oturum değişikliği ve helper yeniden başlaması

- Ekran süreci gözetmenin oturumunda doğar; mutex ve Job Object oturuma özgüdür.
- Helper yeniden başlarsa önceki örneğin ekran süreci Job Object ile zaten sonlanmıştır; yeni örnek sıfırdan gözetir. Önceki örnekten kalmış bir süreç olsa bile 5 sn sessizlikten sonra kendiliğinden çıkar; o ana kadar yeni süreç mutex nedeniyle başlamaz.
- Normal kapanışta (`WM_ENDSESSION`, konsol kapanışı) gözetmen kanalı kapatır, 1,5 sn bekler, gerekirse sonlandırır.
- **Sınanmadı:** oturum kilidi, hızlı kullanıcı değiştirme, RDP, uyku/uyanma sırasında ekran süreci.

### 19.9 Ölçümler (Windows CI, tek çalıştırma; dağılım ölçülmedi)

Kaynak: `windows-p1e6b0` [48088392286](https://github.com/mehmetakarim/Kindora/actions/runs/48088392286) ve [48090382392](https://github.com/mehmetakarim/Kindora/actions/runs/48090382392) (iki çalıştırmanın değerleri).

| Ölçüm | Değer | Kim kaldırdı |
|---|---|---|
| Açılma (agent uyguladı → pencere; süreç başlatma dahil) | 693–1 140 ms | — |
| Kapanma (DEV `release` → pencere) / süreç çıkışı | 737–785 ms / +206–268 ms | ekran süreci (kod 0) |
| Agent durdu → pencere yok | 762–991 ms | ekran süreci (kod 0) |
| UI iş parçacığı dondu → pencere yok | 3 280–3 341 ms | **dış watchdog** (`ui_stalled`) |
| Ekran sürecinin **tamamı** askıda → süreç sonlandı | 2 803–2 848 ms | **dış watchdog** (`heartbeat_lost`) |
| Helper öldürüldü, ekran süreci **askıdayken** → pencere yok | 31–32 ms | **Job Object** |
| Helper süreci dondu → pencere yok | 4 769–4 839 ms | ekran süreci (kod 22, `supervisor_silent`) |
| Helper olağan kapandı → pencere yok | 58–63 ms | gözetmen (kanal kapatma) |
| Yetkisiz başlatma / ikinci ekran süreci | çıkış kodu 23 / 24, pencere yok | ekran süreci |
| CPU, pencere açıkken 10 sn (helper + ekran süreci) | ≤ %0,16 (ölçüm çözünürlüğü düzeyinde) | — |
| Kullanım süresi, ekran süreci öldürülürken (benzetilmiş girdi) | etkin süre 28 sn'de 0 → 26 sn | — |
| 120 sn sabit + 4 uygula/kaldır döngüsü | helper özel bellek 1 456 → 1 392 KB; tanıtıcı 148 → 149; iş parçacığı 8 → 5; süreç sayısı hep 2; toplam 5 süreç başlatıldı | — |

- Hepsi 10 sn kabul sınırının altındadır. En uzun yol gözetmenin donmasıdır (≈ 4,8 sn).
- Bellek ve tanıtıcı ölçümü ≈ 4 dakikalık bir örnektir; saatler süren çalıştırma **yapılmadı**.
- Ekran sürecinin kendi kararıyla kapandığı yollar E.6A ile aynıdır (§18.6); süreç başlatma açılışa ≈ 0,2–0,5 sn ekler.

### 19.10 Açık riskler ve sağlanmayan garantiler

- **Gözetmen ve ekran süreci birlikte donarsa pencere kalır.** Yalnız biri donarsa kalkar (ölçüldü). Koşulsuz garanti verilmez; işletim sistemi düzeyinde üçüncü bir gözetmen yoktur. Değerlendirme ve karar önerisi: §21.
- **Gözetmen ekran sürecinin bildirdiği UI yaşına güvenir.** Kalp atışı düzgün ama içeriği yanlış olan (hatalı ama canlı) bir süreç UI takılmasını gizleyebilir. Kanıt kaybı ise gözetmenin **kendi** sorgusuyla ölçülür; buna bağlı değildir.
- **Sahte agent:** agent çalışmıyorken aynı kullanıcı adına çalışan bir program aynı adla boru açıp sahte `RESTRICTED` yanıtı verebilir (helper sunucunun kimliğini doğrulamıyor; E.5B'den beri geçerli). Bu pencere için zararsız; tam ekrandan önce ele alınmalı (§19.11). **E.6B.0A'da ele alındı: §20.**
- **Aynı kullanıcı / yönetici** süreçleri, bayrağı ve dosyaları değiştirebilir (ADR-0012).
- **Taşıma kusuru (OBS-014)** bu aşamada düzeltildi. Düzeltmesiz sürümde saniyede bir sorgulayan bağlantılar ara sıra kopuyor, ekran süreci bunu güvenilmeyen durum sayıp pencereyi kapatıyordu (fail-open doğru çalışıyordu, ama pencere titriyordu). Düzeltme sonrası uzun süreli (≥ 1 saat) çalıştırma yapılmadı. [docs/solutions.md](../solutions.md).
- **Watchdog'un açıklanmamış tek öldürmesi ([OBS-016](../solutions.md), E.6B.0A):** 60 dakikalık ilk çalıştırmada dış watchdog, enjekte edilmiş bir takılma yokken bir ekran sürecini `ui_stalled` ile sonlandırdı (pencere ≈ 2 sn kayboldu, geri geldi). Tanılamalı ikinci çalıştırmada tekrarlanmadı; **kök neden bilinmiyor**. 3 sn'lik eşik değiştirilmedi. **E.6B.0B'de** UI iş parçacığındaki bloklayıcı işlemler kaldırıldı ve üç yeni 60 dakikalık çalıştırma temiz geçti (§22); tarihsel kök neden yine de **kanıtlanmadı**.
- **Açılış gecikmesi** artık süreç başlatmayı içerir; ardışık iki kısıtlama arasında en az 2 sn bekleme vardır.
- Kullanıcı kapattıktan sonra aynı dönemde **yeni istekle** gelen kısıtlamanın yeniden gösterilmesi yalnız model testinde sınandı (agent etkin kısıtlama varken yeni isteği reddeder).

### 19.11 Sonraki kabul kapıları (her biri ayrı onay; hiçbiri başlamadı)

| Kapı | İçerik | Ön koşul |
|---|---|---|
| **E.6B.0** (bu bölüm) | Ayrı süreç, dış watchdog, Job Object; normal pencere | — |
| **E.6B.0A** (§20–§21) | Agent sunucu kimliği doğrulaması; birlikte donma kararı; 60 dk dayanıklılık | E.6B.0 |
| **E.6B.0B** (§22) | Watchdog güvenilirliği: UI iş parçacığından bloklayıcı işlemlerin çıkarılması; gerçek takılma / yanlış pozitif ayrı kanıtı; üç 60 dk çalıştırma | E.6B.0A |
| **E.6B.1** | Tek monitörde, en üstte **olmayan** tam boyutlu pencere; kurtarma yolları kanıtı (iki süreç donmuşken de, §21.4–§21.5) | E.6B.0B kabulü; kullanıcının ayrı onayı (§21 kararı 2026-12-09'da koşullu onaylandı); OBS-016 kalan riskinin (§22.5) kabulü |
| **E.6B.2** | Çoklu monitör, ölçek (%100/%125/%150), monitör tak/çıkar | E.6B.1 **nihai** kabulü: teknik CI kabulü + gerçek konsol kurtarma kabulü (§23.7) |
| **E.6B.3** | `WS_EX_TOPMOST`, odak davranışı | E.6B.2; birlikte donma için üçüncü mekanizma (§21.4) |
| **Lenovo** | Gerçek cihaz, gerçek konsol oturumu | CI kabulü + kullanıcı onayı |

E.6B.1 için önerilen kabul kriterleri:

1. Pencere tek (birincil) monitörün çalışma alanını kaplar; `TOPMOST` **değildir**; odak çalmaz; kanca ve girdi engelleme yoktur.
2. **Kurtarma yolları pencere tam boyuttayken kanıtlanır** (her biri ölçümle): Ctrl+Alt+Del ekranı ve Görev Yöneticisi açılır ve öne gelir; Alt+Tab ile başka pencereye geçilir; oturum kapatma çalışır; yönetici DEV `release` ile ≤ 10 sn'de kaldırır. Biri engelleniyorsa tasarım değiştirilir.
3. §19.5 tablosundaki her satır tam boyutlu pencereyle yeniden ölçülür; hedef sınır yeniden belirlenir (10 sn tam ekranda uzun olabilir).
4. Gözetmen ve ekran sürecinin birlikte donması için karar: ya kabul edilen ve belgelenen risk, ya da üçüncü bir bağımsız mekanizma (ör. Zamanlanmış Görev denetimi). Kanıtsız garanti yazılmaz.
5. Helper'ın bağlandığı sunucunun gerçekten agent olduğunu doğrulaması (boru sunucusu süreç kimliği) ya uygulanır ya da riski açıkça kabul edilir. **Uygulandı: §20 (E.6B.0A).**
6. OBS-014 düzeltmesi yerinde; uzun süreli çalıştırmada (≥ 1 saat) kendiliğinden kopma ve pencere titremesi yok. **E.6B.0A: iki 60 dakikalık çalıştırmada kendiliğinden kopma ve protokol hatası yok; ancak ilkinde watchdog bir ekran sürecini nedeni bilinmeden sonlandırdı (pencere ≈ 2 sn kayboldu; OBS-016). E.6B.0A'da bu kriter karşılanmış sayılmadı. E.6B.0B: sağlamlaştırma sonrası üç 60 dakikalık çalıştırmada kopma, protokol hatası, watchdog öldürmesi ve gereksiz pencere yeniden oluşturma yok (§22, tasks.md).**
7. Kaydedilmemiş iş açıkken kısıtlama başlar ve biter; hiçbir uygulama kapatılmaz, hiçbir girdi yutulmaz.
8. Çocuk deneyimi metni cezalandırıcı değildir; danger rengi yoktur; azaltılmış hareket desteklenir (nihai Filiz tasarımı ayrı iştir).
9. Varsayılan kapalı kalır; Lenovo'ya kurulum ayrı onaydır.

### 19.12 Doğrulama

Test ortamları ve sonuçlar [docs/tasks.md](../tasks.md) TASK-010 içindedir (macOS: karar mantığı, denetim kanalı ve sahte süreçle süreç işlemleri; Windows CI: gerçek LocalService agent'ı, gerçek helper, gerçek ayrı süreç ve pencere; 18 senaryo).

## 20. P1.E.6B.0A — Agent sunucu kimliğinin doğrulanması (2026-12-09)

**Durum:** Kodlandı; Windows CI sonuçları [docs/tasks.md](../tasks.md) TASK-010 içinde. Lenovo'da ve standart (yükseltilmemiş) hesapta doğrulanmadı. E.6B.1 **başlamadı**.

### 20.1 Tehdit

Agent çalışmıyorken (durmuş, çökmüş, henüz başlamamış) aynı oturumdaki başka bir süreç `\\.\pipe\kindora-agent-v1` adını alıp her `GET_RESTRICTION` sorgusuna taze `RESTRICTED` yanıtı verebilir. E.6B.0'a kadar helper sunucuyu doğrulamıyordu; ekran bu yanıtla açılırdı. Normal boyutlu tanılama penceresinde zararsızdır; tam boyutlu veya `TOPMOST` pencerede aynı kullanıcının bir programı ekranı istediği kadar açık tutabilirdi.

Var olan korumalar bu tehdidi kapatmaz: boru DACL'i ve `FILE_FLAG_FIRST_PIPE_INSTANCE` yalnız agent **çalışırken** ikinci sunucuyu engeller; `SECURITY_IDENTIFICATION` yalnız sahte sunucunun helper'ı taklit etmesini engeller.

### 20.2 Değerlendirilen yöntemler

| Yöntem | Sonuç |
|---|---|
| Yalnız `GetNamedPipeServerProcessId` + exe adı/yolu | **Yetersiz.** Standart kullanıcı LocalService sürecini açıp yolunu okuyamaz (agent'ın süreç DACL'ini gevşetmek gerekirdi); yol tek başına kimlik değildir; PID yeniden kullanılabilir. |
| Sunucu süreç belirtecinin okunması | Helper'ın agent sürecini açması gerekir → agent'ın ayrıcalık/DACL modeli değişir. Seçilmedi. |
| **Boru nesnesinin sahibi** (bağlı tanıtıcının güvenlik tanımlayıcısı) | **Seçildi (1. katman).** PID'e dayanmaz, yarış penceresi yoktur; standart kullanıcı sahibi başka bir SID yapamaz (`SeRestorePrivilege`). |
| **Servis Denetim Yöneticisi (SCM) kaydı** + sunucu PID'i | **Seçildi (2. ve 3. katman).** "LocalService olarak çalışan herhangi bir süreç"i "Kindora servisinin süreci"ne daraltır. Servis kaydını yalnız yönetici değiştirir; sorgu yönetici gerektirmez. |
| Servis SID'i (`NT SERVICE\KindoraAgentDev`) ile boru sahipliği / DACL | En güçlüsü, ama servis kurulumunu (`sidtype`) ve boru DACL'ini değiştirir → **uygulanmadı**; ayrı ADR değişikliği ve onay gerekir (§20.6). |

### 20.3 Tasarım

Karar saf bir işlevdir (`ipc_protocol::transport::server_identity::judge`); işletim sistemi olguları bağlantı kurulur kurulmaz **aynı tanıtıcı üzerinden** toplanır. Hepsi sağlanmalıdır:

1. **Boru sahibi `S-1-5-19` (LocalService).** `GetSecurityInfo(OWNER_SECURITY_INFORMATION)`; okunamıyorsa ret.
2. **SCM'de `KindoraAgentDev` servisi:** `SERVICE_RUNNING`, kendi sürecinde (`SERVICE_WIN32_OWN_PROCESS`), hesabı `NT AUTHORITY\LocalService`, yürütülebilir dosyası **helper'ın kendi klasöründeki** `kindora-agent.exe` (tırnaksız, boşluklu yol belirsiz sayılır ve reddedilir).
3. **Borunun bildirdiği sunucu PID'i = SCM'nin bildirdiği servis PID'i.**

- Yalnız ekran rolleri doğrular: gözetmen (`activity --dev-restriction-surface`) **ve** ekran süreci (`surface`), birbirinden bağımsız. Doğrulanamayan sunucuya **tek bayt gönderilmez**; bağlantı bırakılır, 5 sn sonra yeniden denenir; karar `untrusted:agent_unverified` → ekran yok (**fail-open**).
- Doğrulama **bağlantı başınadır**. Agent yeniden başlayınca eski bağlantı kopar; yeni bağlantı yeniden doğrulanır (önceki sonuç kullanılmaz).
- Agent, IPC protokolü, boru DACL'i, servis kurulumu, helper yetkilendirmesi ve ayrıcalıklar **değişmedi**. Helper yalnız okur (boru sahibi, servis durumu ve yapılandırması).
- Etkinlik raporlaması, köprü ve tek seferlik tanılama komutları (`kindora-helper restriction` vb.) doğrulama **yapmaz**: ekran açamazlar. Sahte bir sunucu bu bağlantılardan yalnız "son girdiden bu yana geçen süre" değerini görür.

### 20.4 Yarışlar ve PID yeniden kullanımı

- **Sahte sunucu yarışı / ad alma:** adı önce sahte süreç alırsa gerçek agent başlamaz (`FILE_FLAG_FIRST_PIPE_INSTANCE`); helper sahte sunucuyu sahiplikten reddeder. Ekran açılmaz; agent çalışmadığı için kısıtlama da yoktur.
- **TOCTOU:** sahiplik bağlı tanıtıcının nesnesinden okunur; doğrulamadan sonra aynı tanıtıcı kullanılır. Sunucu süreci ölürse tanıtıcı kopar ve yeni bağlantı yeniden doğrulanır.
- **PID yeniden kullanımı:** SCM, çalışan servisin sürecini tutar; `RUNNING` bildirilen PID o sırada başka sürece ait olamaz. Sahte sunucunun ayrıca LocalService sahipli bir boru açmış olması gerekir.

### 20.5 Sağlanmayan garantiler

- **Yönetici / SYSTEM:** servis kaydını, dosyaları ve boru sahipliğini değiştirebilir; agent'ın yerine geçebilir. Engellenmez (ADR-0012).
- **LocalService olarak kod çalıştırabilen saldırgan:** 1. katmanı geçer. 2.–3. katman, Kindora servisi çalışmıyorken ve PID uyuşmuyorken reddeder (CI'da sınandı). `GetNamedPipeServerProcessId` değerinin böyle bir saldırgan tarafından yanıltılamayacağı **kanıtlanmadı**; kesin ayrım servis SID'i gerektirir (§20.6).
- **Standart (yükseltilmemiş) hesapta** SCM sorgu hakları ve boru sahibinin okunması CI'da sınanmadı (CI helper'ı yükseltilmiş çalışır). Varsayılan servis güvenlik tanımlayıcısı etkileşimli kullanıcıya sorgu hakkı verir; sorgu başarısız olursa sonuç **ekran yok**tur (güvenli yön).
- Doğrulama, agent'ın **doğru** yanıt verdiğini değil, yanıtı **Kindora servisinin** verdiğini gösterir.

### 20.6 Ertelenen sağlamlaştırma (ayrı onay gerekir)

Servisi `sc sidtype KindoraAgentDev unrestricted` ile kurmak ve boruyu servis SID'ine sahiplendirmek, "başka LocalService süreci" sınıfını PID'e dayanmadan kapatır. Kurulum betiklerini, servis kimliğini ve boru DACL'ini değiştirdiği için bu aşamada **yapılmadı**.

## 21. P1.E.6B.0A — Birlikte donma: risk değerlendirmesi ve karar önerisi (2026-12-09)

**Durum:** Yalnız karar belgesi. Yeni servis, Zamanlanmış Görev veya süreç **eklenmedi**. Karar kullanıcınındır.

### 21.1 Senaryo

Activity Helper (gözetmen) çalışmayı durdurdu **ve** ekran sürecinin bütün iş parçacıkları durdu; agent kısıtlamayı kaldırdı; pencere kendiliğinden kapanamıyor.

### 21.2 Mevcut mekanizmalar neden yetmez

| Mekanizma | Neye bağlı | Bu senaryoda |
|---|---|---|
| Job Object (`KILL_ON_JOB_CLOSE`) | Gözetmen sürecinin **sonlanmasına** (son tanıtıcının kapanması) | Donmuş süreç tanıtıcıyı tutar; tetiklenmez |
| Dış watchdog (kalp atışı 3 sn, kanıt 5 sn) | Gözetmenin iş parçacıklarının çalışmasına | Gözetmen donuk; karar veremez |
| Ekran sürecinin gözetmeni izlemesi (5 sn) | Ekran sürecinin iş parçacıklarına | Ekran süreci donuk |
| Süreç içi watchdog (E.6A) | Aynı sürecin başka bir iş parçacığına | Bütün süreç donuk |
| Agent | — | Oturum 0, LocalService: kullanıcı sürecini sonlandıramaz; sonlandırma yetkisi verilmesi en az ayrıcalık ilkesini bozar |

İki süreç birbirini izler; üçüncü bir gözlemci yoktur. Ortak nedenler mümkündür: aynı ikili, aynı oturum, bellek baskısı, güvenlik yazılımı, süreç ağacını askıya alan bir araç.

### 21.3 Seçenekler

- **A — Yalnız kullanıcı kurtarma yolları ve belgelenmiş sınırlama.** Ctrl+Alt+Del (güvenli masaüstü), Görev Yöneticisi, Alt+Tab, oturum kapatma; ayrıca Windows'un yanıt vermeyen pencereyi "hayalet pencere" ile değiştirip kapatılabilir kılması.
- **B — Bağımsız, düşük yetkili üçüncü gözetim.** Kullanıcı oturumunda ayrı bir süreç veya dakikalık Zamanlanmış Görev; ekran sürecinin kalp atışı bayatsa onu sonlandırır.
- **C — İşletim sistemi yaşam döngüsüyle daha güçlü sonlandırma.** İncelenenler: Job Object süre sınırları (yalnız **CPU** süresi sayar; donmuş süreç CPU harcamaz → işe yaramaz); agent'a sonlandırma yetkisi (ayrıcalık yükseltir → reddedildi); ayrı masaüstü (donarsa kullanıcı o masaüstünde kalır → daha kötü); süreç içi zamanlayıcılar (donmuş süreçte çalışmaz). **Sonuç:** canlı bir gözlemci olmadan "yenilenmezse sonlandır" diyen bir Windows ilkesi bulunamadı. İşletim sisteminin kendiliğinden sağladığı yalnız iki şey vardır: hayalet pencere (kullanıcı başlatır) ve oturum kapanışı.

| Ölçüt | A | B | C |
|---|---|---|---|
| Güvenlik | Yeni saldırı yüzeyi yok | Yeni süreç + sonlandırma yetkisi; hedefi PID'siz tanımlamak gerekir | Uygulanabilir güvenli biçimi yok |
| Güvenilirlik | Kullanıcının yolu bilmesine bağlı | Ortak nedenli donmada (aynı oturum) o da donabilir; garanti koşulsuz olmaz | — |
| Karmaşıklık | Yok | Yüksek: yaşam döngüsü, tek örnek, yeniden başlatma fırtınası, yanlış sonlandırma | — |
| Bakım yükü | Belge + test | Kurulum betikleri, görev tanımı, ek CI | — |
| Tek hata noktası | Kullanıcı | Görev Zamanlayıcı veya üçüncü süreç | — |
| Oturum geçişleri | Etkilenmez | Kullanıcı başına görev; kullanıcı değiştirme ve kilitte ayrı sınama | — |
| Standart kullanıcı | Çalışır | Çalışır (kendi sürecini sonlandırır) | Yönetici/SYSTEM gerektirir |
| Ekranın açık kalma riski | Kullanıcı müdahalesine kadar | Görev aralığıyla sınırlı (≥ 1 dk), koşulsuz değil | — |

### 21.4 Öneri

- **E.6B.1 (tek monitör, `TOPMOST` olmayan tam boyut) öncesi kabul edilebilir risk:** birlikte donma, **A seçeneğiyle** — pencere en üstte olmadığı için kullanıcı başka pencereye geçebilir. Koşul: kurtarma yolları **iki süreç de donmuşken** ölçümle kanıtlanır (E.6B.1 kabul kriteri): Alt+Tab, Görev Yöneticisi, Ctrl+Alt+Del, oturum kapatma ve hayalet pencere üzerinden kapatma. Pencere kapatma olanağını korur; hayalet pencere davranışı kapatılmaz.
- **E.6B.1 öncesi teknik olarak giderilmesi gerekenler:** sahte agent (§20) ve `windows-p1e5a` hatasının kök nedeni bu aşamada giderildi. Uzun süreli çalıştırma yapıldı, ama **yeni bir açık gözlem** çıkardı: watchdog'un nedeni bilinmeyen tek öldürmesi ([OBS-016](../solutions.md)). E.6B.1'den önce nedeni bulunmalı ya da etkisi (tam boyutlu pencerenin ≈ 2 sn kaybolması) kullanıcı tarafından açıkça kabul edilmelidir.
- **E.6B.3 (`TOPMOST`) öncesi kabul edilemez:** birlikte donmanın yalnız A ile bırakılması. O kapıdan önce B için ayrı ADR, uygulama ve "iki süreç donmuş, üçüncü mekanizma kaldırıyor" kanıtı gerekir; aksi hâlde `TOPMOST` uygulanmaz.
- **C** önerilmez.
- Hayalet pencere davranışı bu depoda **ölçülmedi**; E.6B.1 PoC'sinde doğrulanmadan güvence sayılmaz.

### 21.5 Karar (kullanıcı, P1.E.6B.0B yetkilendirmesi, 2026-12-09)

**A seçeneği koşullu onaylandı.** E.6B.1'de birlikte donma sırasında kullanıcı kurtarma yollarının **gerçek kanıtı zorunludur**. Bu karar `TOPMOST` için **geçerli değildir**; E.6B.3 öncesi bağımsız üçüncü gözetim yeniden ele alınacaktır.

Bu karar E.6B.1'i başlatmaz: E.6B.1 ayrı onay ister ve bu aşamada **NO-GO** olarak bırakılmıştır.

## 22. P1.E.6B.0B — Watchdog güvenilirliği sağlamlaştırması (OBS-016, 2026-12-09)

Kapsam: ekran sürecinin UI iş parçacığını, normal çalışmada yanlışlıkla "takıldı" saydırabilecek bloklayıcı işlemlerden arındırmak. **Değişmeyenler:** ekran süreci ayrı; tek raporlayıcı `activity`; dış watchdog; Job Object sahipliği; fail-open; **3 sn'lik UI takılma eşiği**; agent ve IPC güvenliği. Tam boyutlu pencere ve `TOPMOST` yok.

### 22.1 UI iş parçacığındaki işlemlerin sınıflandırması

Kategoriler: **1** kesinlikle kısa ve bloklamayan · **2** işletim sistemi koşullarında bloklayabilen · **3** başka iş parçacığına taşınması gereken · **4** yalnız DEV test modunda kullanılan.

| İşlem (E.6B.0A'daki hâli) | Kategori | E.6B.0B'de |
|---|---|---|
| Her 200 ms'de takılma işaret dosyası için `path.exists()` (yalnız `--dev-surface-stall-ui` verildiyse; **bütün CI ve dayanıklılık çalıştırmalarında veriliyordu**) | 2 + 4 → 3 | **Taşındı**: dosyayı yalnız `surface-dev-flags` iş parçacığı okur; UI bir atomik okur. Bayrak verilmezse iş parçacığı hiç başlatılmaz. |
| Denetleyici kilidi (`Mutex<Controller>`); sorgu iş parçacığı 30 sn'de bir **kilidi tutarken** sayaçları dosyaya yazıyordu | 2 → 3 | **Düzeltildi**: sayaçlar kilit altında kopyalanır, kayıt kilit bırakıldıktan sonra yazılır. Kilidin altında artık yalnız bellek işlemi var. |
| 1 sn'yi aşan adım boşluğunun UI iş parçacığından dosyaya yazılması (E.6B.0A tanılaması) | 2 → 3 | **Taşındı**: UI kaydı bloklamayan bir kanala bırakır; sorgu iş parçacığı yazar. |
| Pencere durumu değişince yazılan kayıt satırı (`surface_shown`, `surface_hidden`, `surface_dismissed_by_user`, `surface_window_failed`) | 2 | **Yerinde bırakıldı** (yalnız geçiş anında, sürekli değil). Kalan risk: §22.5. |
| `text` kilidi (boyama metni), `CURRENT` kilidi | 1 | Değişmedi: yalnız bellek kopyası sırasında tutulur. |
| Atomik okuma/yazma (`ui_beat_ms`, `hwnd`, bayraklar, sayaçlar) | 1 | — |
| `CreateWindowExW`, `ShowWindow`, `DestroyWindow`, `InvalidateRect`, `WM_PAINT` içinde GDI (`DrawTextW`) | 2 | Değişmedi: pencere işlemleri UI iş parçacığında yapılmak zorundadır. Ölçülür (`ui_step_max_us`). |
| `GetMessageW` / `DispatchMessageW`; başka sürecin `SendMessage` iletileri | 2 | Değişmedi; ileti döngüsünün kendisi. |
| Bloklayıcı IPC veya kanal işlemi | — | **Yok**: agent sorgusu ayrı iş parçacığında (`surface-query`), kalp atışı ayrı iş parçacığında (`surface-heartbeat`, yalnız atomik okur). UI'nin kanala gönderimi bloklamaz. |
| `WM_TIMER` (200 ms) | 2 | Düşük öncelikli iletidir: kuyrukta başka ileti varken üretilmez. "UI yaşı" artık yalnız zamanlayıcı adımına değil **ileti döngüsünün canlılığına** bağlıdır (§22.2). |

### 22.2 UI yaşının ölçümü

- Önce: `ui_beat_ms` yalnız zamanlayıcı adımında güncelleniyordu; yani "UI yaşı" = "son zamanlayıcı adımından beri geçen süre". Zamanlayıcı iletisinin gecikmesi ile döngünün takılması ayırt edilemiyordu.
- Şimdi: döngü **herhangi bir** ileti aldığında ve her zamanlayıcı adımında güncellenir. Döngü ileti işliyorsa yanıt veriyordur. Gerçek takılmada (döngü bir çağrıda bekliyor) hiçbir ileti alınmaz; yaş büyür.
- Zamanlayıcı adımları ayrıca sayılır ve dağılımı kaydedilir (`ui_ticks`, adımlar arası süre kovaları ≤ 250 / ≤ 500 / ≤ 1000 / ≤ 3000 / > 3000 ms, en uzun aralık, en uzun adım süresi). 1 sn'yi aşan her aralık `surface_ui_gap` olarak yazılır: zamanlayıcı gecikmesi artık **gizlenmez**, ama tek başına süreci sonlandırmaz.
- Eşik (3 sn), kalp atışı aralığı (500 ms) ve zaman aşımı (3 sn) **değişmedi**.
- Kalan sınır: ileti yağmuru altında zamanlayıcı adımı (kararı uygulayan adım) gecikebilir; pencere o sürede kendiliğinden kapanamaz. Bu durumda gözetmen kendi sorgusuyla kanıt kaybını görür ve süreci 5 sn'de sonlandırır (fail-open korunur).

### 22.3 Gözetmen sayaçları

`supervisor_stats` artık şunları da yazar: aynı sürecin ardışık kalp atışları arasındaki en uzun süre (`hb_gap_max_ms`), 1 sn'yi aşan aralık sayısı (`hb_gaps_over_1s`), pencere görünürken bildirilen en yüksek UI yaşı (`ui_age_max_ms`). Karar mantığı değişmedi.

### 22.4 Eşikler ve ölçülen fail-open süreleri (Windows CI, [48314712502](https://github.com/mehmetakarim/Kindora/actions/runs/48314712502); tek çalıştırma, dağılım değildir)

| Durum | Mekanizma (eşik) | Pencerenin kalkması |
|---|---|---|
| UI ileti döngüsü gerçekten takıldı (4 sn) | Dış watchdog, UI yaşı > 3 sn | 3 186 ms (bildirilen UI yaşı 3 016 ms); yeni süreç 1 331 ms sonra |
| Ekran sürecinin bütün iş parçacıkları dondu | Dış watchdog, kalp atışı 3 sn | 2 838 ms (son kalp atışından 3 025 ms) |
| Ekran süreci çöktü | İşletim sistemi | < 20 ms; yeni süreç 2 200 ms sonra |
| Kısıtlama kaldırıldı (DEV dosyası) | Agent yoklaması 5 sn + sorgu 1 sn | 4 969 ms; 12 sn yeniden açılmadı |
| Kullanıcı pencereyi kapattı | Ekran süreci (kod 20) | < 20 ms; 8 sn yeniden açılmadı |
| Agent durdu | Bağlantı kaybı | 982 ms; yeniden başlayınca 8 sn açılmadı |
| `activity` helper'ı dondu | Ekran süreci, gözetmen sessizliği 5 sn | 5 030 ms |
| `activity` helper'ı sonlandırıldı | Job Object | 47 ms |
| Tanılama/dosya erişimi 5 sn gecikti, UI sağlıklı | — (hiçbir şey sonlandırılmamalı) | **Kalkmadı**; öldürme 0 |
| Tanılama iş parçacığı 20 sn dondu, UI sağlıklı | — | **Kalkmadı**; öldürme 0; UI yaşı en çok 201 ms |

### 22.5 Açık riskler ve sağlanmayan garantiler

- **OBS-016'nın tarihsel kök nedeni kanıtlanmadı.** Kaldırılan dosya denetimi olayın gerçekleştiği çalıştırmada UI iş parçacığındaydı; bu onu **aday** yapar, **neden** yapmaz ([OBS-016](../solutions.md)).
- Pencere durumu değişirken UI iş parçacığı kayıt dosyasına bir satır yazar. Yazım 3 sn'den uzun bloke olursa ve pencere o an görünürse süreç sonlandırılır (pencere kalkar: fail-open yönü; ardından yeniden açılır). Geçiş başına bir kez, sürekli değil. Gidermek için kayıt yazımının tamamen ayrı bir iş parçacığına alınması gerekir (süreç çıkışında kayıt kaybı ve sıralama değişikliği riskleriyle); bu aşamada yapılmadı.
- GDI ve pencere çağrıları UI iş parçacığında kalır; masaüstü bileşenleri (DWM, oturum geçişi) yanıt vermezse bloke olabilirler. Bu gerçek bir UI takılmasıdır ve watchdog'un görevidir.
- Gözetmen UI yaşı için ekran sürecinin bildirimine güvenir (§19.10); CI'da işletim sisteminin gözünden de doğrulanır (`SendMessageTimeout`), üretimde değil.
- Birlikte donma: §21 (A koşullu onaylandı; `TOPMOST` için geçerli değil).

## 23. P1.E.6B.1 — Tek monitörde tam boyutlu pencere ve kurtarma kabulü (2026-12-23)

Kullanıcı onayı (2026-12-23): yalnız izole DEV/CI ortamında, tek monitörde, `TOPMOST` **olmayan** tam boyutlu tanılama penceresi. Lenovo kurulumu, E.6B.2 ve E.6B.3 onaylanmadı.

### 23.1 Güvenlik ön kapısı (tam boyuttan önce, mevcut normal pencereyle)

Senaryo: gözetmen (`activity`) **ve** ekran süreci birlikte donmuş (bütün iş parçacıkları askıda), agent kısıtlamayı kaldırmış (`FREE`). Pencere kendiliğinden kapanamaz. Betik: `ci/p1e6b1-recovery-gate.ps1`; iş akışında tam boyut işi bu işe bağlıdır (`needs`).

| Ölçüm (Windows CI) | Normal pencere | Tam boyutlu pencere |
|---|---|---|
| R1: pencere 20 sn sonra hâlâ duruyor (beklenen; garanti yok) | evet | evet |
| R2: başka uygulama penceresi üstüne yerleşir ve ön plana gelir (`TOPMOST` değil) | evet | evet |
| R3: Görev Yöneticisi başlatılır ve pencere gösterir | evet | evet |
| R4: donmuş ekran sürecini sonlandırmak (`taskkill`) pencereyi kaldırır | 78–94 ms | 63 ms |
| R5: donmuş helper'ı sonlandırmak pencereyi kaldırır (Job Object) | 47–79 ms | 78 ms |
| R6: Windows pencereyi "yanıt vermiyor" sayıyor mu / hayalet pencere | **hayır / yok** (16 sn) | **hayır / yok** (16 sn) |
| R6: sistemin "görevi sonlandır" çağrısı (`EndTask`) | pencere 0–28 ms'de kalktı | 32 ms |

- **Bulgu:** askıya alınmış süreçte Windows pencereyi "yanıt vermiyor" olarak işaretlemedi ve hayalet pencere oluşturmadı. **Hayalet pencere bir kurtarma yolu olarak güvence sayılmaz.** Gerçek bir takılmada (iş parçacığı çalışıyor ama ileti işlemiyor) davranış farklı olabilir; ölçülmedi.
- Karar: risk beklenenden yüksek değil (pencere en üstte değil, başka pencere üstüne gelir, süreçlerden herhangi birini sonlandırmak pencereyi kaldırır) → tam boyutlu moda geçildi.
- **CI'nın doğrulayamadığı ve NOT RUN kalanlar:** fiziksel klavyeyle Alt+Tab; Ctrl+Alt+Del ve güvenli masaüstü; Görev Yöneticisi'nin bir kişi tarafından kullanılması; oturum kapatma / kullanıcı değiştirme; bir kişinin yanıt vermeyen pencereyi kapatması; gerçek konsol oturumu. Benzetimler PASS sayılmadı.

### 23.2 Tam boyutlu görünüm

- Aynı ayrı süreç (`kindora-helper surface`), aynı pencere sınıfı, aynı yaşam döngüsü. Yalnız **boyut, başlık ve çizim** farklıdır.
- Etkinleştirme: `kindora-helper activity --dev-restriction-surface --dev-surface-full-size`. Bayrak tek başına, `bridge` ile veya elle başlatılan `surface` ile reddedilir. Bayrak yoksa E.6B.0B'deki normal boyutlu pencere aynen korunur. Varsayılan kurulum davranışı değişmedi (hiçbir bayrak kurulmaz).
- Konum ve boyut: **birincil** monitörün çalışma alanı (`SPI_GETWORKAREA`; görev çubuğu açıkta kalır). Çalışma alanı okunamazsa normal boyut kullanılır. Diğer monitörler kaplanmaz.
- Biçem iki görünümde aynıdır: `WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU` (başlık çubuğu ve kapatma düğmesi), `WS_EX_NOACTIVATE | WS_EX_APPWINDOW`, `SW_SHOWNOACTIVATE`. **Yok:** `WS_EX_TOPMOST`, `WS_POPUP`, klavye/fare kancası, girdi engelleme, başka süreci sonlandırma, oturum kilidi, güvenli masaüstüne müdahale. İş akışı kaynakta bu çağrıları arar (`SetWindowsHookEx`, `BlockInput`, `LockWorkStation`, `RegisterHotKey`, `ClipCursor`, `SetCapture`, `HWND_TOPMOST`, `WS_EX_TOPMOST`).
- **Tam boyut tek başına bir kullanım kısıtlaması değildir**: kullanıcı pencereyi kapatabilir, başka pencereye geçebilir, üstünde çalışabilir.

### 23.3 Görünüm (geçici; nihai Filiz tasarımı değildir)

- Bloklar: açık DEV/test göstergesi · "Kindora" başlığı · "Şimdi mola zamanı" · kısa açıklama · agent'ın bildirdiği kalan süre · yardım ve kurtarma açıklaması (büyüğüne haber ver; pencere X ile kapatılabilir, hiçbir şeyi engellemez).
- Metin Türkçe ve çocuğa hitap eder; cezalandırıcı / tehdit içeren ifade, ünlem, teknik terim, yol ve kimlik yoktur (model testi yasak sözcük listesiyle denetler). Renkler onaylı tokenlardan sakin tonlardır (`$kd-bg`, `$kd-primary`, `$kd-ink*`, DEV göstergesi için `$kd-warning-text`); **danger rengi yoktur**.
- Çizim bellekte yapılır ve tek seferde aktarılır (titreme yok); kalan süre saniyede bir güncellenir, pencere yeniden oluşturulmaz.
- **Erişilebilirlik gereksinimleri (kayıt; kabulü E.6B.2 ve nihai tasarımda):**
  - Yazı boyutu pencere yüksekliğiyle ölçeklenir (alt sınırlarla). Sistem metin ölçeği ve %125 / %150 DPI ile doğrulama **yapılmadı**; sürecin DPI farkındalığı bu aşamada ele alınmadı. Çoklu DPI kabulü E.6B.2'ye aittir.
  - Hareket yoktur (animasyon, geçiş, yanıp sönme); "azaltılmış hareket" tercihi bu yüzden kendiliğinden karşılanır. Nihai tasarım hareket eklerse tercih okunmalı ve hareket kapatılabilmelidir.
  - Karşıtlık: metin renkleri onaylı tokenlardan seçildi; karşıtlık oranı bu arka planla ölçülmedi. Ekran okuyucu desteği (UI Automation adları) yoktur — nihai tasarım gereksinimi.

### 23.4 Fail-open ve süreç güvenliği

Mimari değişmedi: LocalService agent yetkili durum kaynağı; `activity` tek raporlayıcı; ekran ayrı süreç; sunucu kimliği doğrulaması (§20); Job Object; dış watchdog; ekran sürecinin kendi denetimi; DEV dosyası ve tekrar oynatma koruması. **Eşikler değişmedi** (UI 3 sn, kalp atışı 3 sn, kanıt 5 sn, gözetmen sessizliği 5 sn).

### 23.5 Tam boyutlu pencereyle ölçülen süreler (Windows CI, [51293607436](https://github.com/mehmetakarim/Kindora/actions/runs/51293607436); tek çalıştırma)

Normal pencere sonuçları bu tabloda kanıt olarak **kullanılmadı**.

| Durum | Pencerenin kalkması |
|---|---|
| Gerçek pencere testi: `FREE` / `DISABLED` / `UNAVAILABLE` / `UNSUPPORTED` / agent kaybı / bayat anlık görüntü / geçersiz yanıt (betikli kaynak) | 994–1 015 ms |
| Süre doldu (agent `FREE`) | son tarihten 1 771 ms sonra |
| DEV `release` | dosya yazıldıktan 5 142 ms sonra (agent yoklaması 5 sn); agent kaldırdıktan ≤ 206 ms |
| DEV dosyası silindi | 5 914 ms |
| Agent durdu | `AGENT_STOP`'tan 951 ms sonra; yeniden başlayınca 8 sn açılmadı |
| Kullanıcı kapattı | 6 ms; 8 sn yeniden açılmadı |
| UI gerçekten takıldı (4 sn) | 3 316 ms (dış watchdog); 1 568 ms sonra yeniden tam boyut |
| Ekran sürecinin bütün iş parçacıkları dondu | 2 789 ms (gözetmen) |
| Ekran süreci çöktü | 4 ms; 2 347 ms sonra yeniden |
| Gözetmen dondu | 5 052 ms (ekran süreci kendisi çıktı) |
| Gözetmen sonlandı | 31 ms (Job Object) |
| İkisi birlikte dondu | **kalkmaz**; elle kurtarma §23.1 |

Hepsi 10 sn hedefinin içinde. En uzun yollar agent'ın 5 sn'lik DEV dosyası yoklamasına bağlıdır (ekran tarafı değil).

### 23.6 Açık riskler ve sağlanmayan garantiler

- **Birlikte donma:** pencere kalır. Tam boyutta çalışma alanını kaplar; görev çubuğu açıktadır, başka pencere üstüne gelebilir. Kurtarma bir **kişinin** işlem yapmasını gerektirir ve gerçek konsolda doğrulanmadı.
- **Hayalet pencere oluşmadı** (§23.1): bu yola güvenilmez.
- Gerçek klavye/fare, güvenli masaüstü, oturum kapatma, kilit, uyku, kullanıcı değiştirme: NOT RUN.
- `WS_EX_NOACTIVATE` pencere tıklamayla etkinleşmez; kapatma düğmesinin fareyle çalışması gerçek donanımda doğrulanmadı (CI'da kapatma iletisiyle sınandı).
- Tam ekran çalışan oyun / özel tam ekran uygulamaları ve görev çubuğu otomatik gizlendiğinde çalışma alanı: sınanmadı.
- DPI ölçeği, çoklu monitör, monitör tak/çıkar: E.6B.2.
- OBS-016'nın tarihsel kök nedeni kanıtlanmamıştır (§22.5); OBS-015 kararı değişmedi.

### 23.7 Kabul kapısı — iki ayrı karar

| Karar | Kapsam | Durum |
|---|---|---|
| **Teknik CI kabulü** | İzole Windows CI'da tam boyutlu pencerenin güvenlik ve yaşam döngüsü testleri, dayanıklılık, regresyon | Sonuç [docs/tasks.md](../tasks.md) E.6B.1 bloğunda |
| **Gerçek konsol kurtarma kabulü** | Gerçek Windows konsolunda Ctrl+Alt+Del, Görev Yöneticisi, Alt+Tab, oturum kapatma, birlikte donma kurtarması | **NOT RUN** — gerçek cihaz kurulumu ayrı kullanıcı onayı ister; bu aşamada istenmedi ve yapılmadı |

İkinci kabul gerçekleşmeden **E.6B.1 nihai PASS sayılmaz** ve E.6B.2'ye geçilmez.

## 24. P1.E.6B.2 — Monitör başına pencere, DPI ve ekran düzeni değişiklikleri (2026-12-23)

Kullanıcı talimatı (2026-12-23): E.6B.2 kodu **izole olarak** (`wp-e6b2` dalı, DEV/CI bayrağı) geliştirilir; **§23.7'deki nihai E.6B.1 kabul şartı değişmez**. Bu bölüm o şartı gevşetmez: `main` birleştirmesi ve Lenovo kurulumu için koşullar §24.9'dadır. E.6B.3 (`TOPMOST`) başlamadı.

Operatörün bildirdiği Lenovo durumu (bu depodan doğrulanamaz; kanıt operatör kaydıdır): Windows 11 Pro 26H2; ana ekran 2560×1600 @%125 (çalışma alanı 2560×1540), ikinci ekran 1920×1080 @%100 (çalışma alanı 1920×1032); E.6B.1 ikilileriyle L1 (normal pencere) ve L2 (tam boyut) temel testleri ile fiziksel Alt+Tab, Ctrl+Shift+Esc, Ctrl+Alt+Del, X ile kapatma ve serbest bırakma başarılı. **Birlikte donma, gerçek oturum kapatma ve diğer bazı kurtarma senaryoları NOT RUN.** Bu sonuçlar E.6B.1 ikilileriyle (DPI farkında olmayan süreç) alınmıştır; E.6B.2 ikilileri Lenovo'da **çalıştırılmadı**.

### 24.1 Tasarım kararı: monitör başına ayrı pencere, tek süreç, tek "ekran"

| Seçenek | Değerlendirme |
|---|---|
| Sanal masaüstünün tamamını kaplayan tek pencere | Reddedildi: görev çubuklarını örter, monitörler arası boşlukları ve farklı ölçekleri doğru çizemez, tek DPI'da kalır |
| Monitör başına ayrı **süreç** | Reddedildi: gözetmen protokolü, Job Object ve kalp atışı çoğalır; "biri öldü, diğerleri ne olacak" belirsizliği doğar |
| **Monitör başına ayrı pencere, tek ekran sürecinde, tek UI iş parçacığında** | **Seçildi:** süreç ayrımı (agent / `activity` gözetmeni / `surface`), denetim kanalı ve bütün eşikler aynı kalır |

- Pencere kümesi **tek birimdir** ("ekran"): `Controller` durumu, `windows_created` / `windows_closed` sayaçları, sürecin çıkış kuralı ve kalp atışındaki `visible` alanı küme içindir. Kalp atışı protokolü ve gözetmen (`supervisor.rs`) **değişmedi**.
- `visible` = kümeden **herhangi bir** pencere görünür. Süreç içi watchdog aynı tanımı kullanır ve kapatma iletisini her pencereye gönderir; süreci sonlandırmak bütün pencereleri kaldırır.
- Kullanıcı pencerelerden birini kapatırsa (`WM_CLOSE`) **hepsi** kapanır ve aynı kısıtlama için yeniden açılmaz (E.6A'daki kural, kümeye uygulanmış). Böylece "biri kapalı, diğerleri açık" gibi gözetimi belirsiz bir ara durum yoktur.
- Kanıt kaybı, süre dolması, DEV `release`, agent / gözetmen kaybı kümenin **tamamını** kaldırır (tek karar, tek döngü).

### 24.2 Kipler ve bayraklar (hepsi yalnız DEV/CI, varsayılan kapalı)

| Bayrak (`activity --dev-restriction-surface` ile) | Görünüm |
|---|---|
| (yok) | Normal boyutlu tanılama penceresi (E.6A) — korunur |
| `--dev-surface-full-size` | **Birincil** monitörün çalışma alanında tek pencere (E.6B.1) — korunur; artık ana monitör / çalışma alanı değişince pencere yeni alana taşınır |
| `--dev-surface-all-monitors` | Etkin **her** monitörün çalışma alanına bir pencere (yeni) |
| `--dev-surface-display-file <yol>` | Yalnız test: monitör düzeni Windows yerine dosyadan okunur (§24.6) |

Bayraklar tek başına, `bridge` ile veya elle başlatılan `surface` ile reddedilir (çıkış kodu 2 / `UNSUPERVISED`). Varsayılan kurulumda hiçbiri etkin değildir. Pencere biçemi üç kipte aynıdır (§23.2): başlık çubuğu ve kapatma düğmesi var; `WS_EX_NOACTIVATE`; **`TOPMOST`, kanca, girdi engelleme, oturum kilidi, odak alma yok**.

### 24.3 Monitörlerin tespiti ve yerleşim (`surface/layout.rs`, `surface/win32.rs`)

- Etkin monitörler `EnumDisplayMonitors` + `GetMonitorInfoW` ile okunur: aygıt adı (`\\.\DISPLAYn`), **çalışma alanı** (`rcWork`: görev çubuğu ve yerleşik araç çubukları hariç), birincil işareti; ölçek `GetDpiForMonitor(MDT_EFFECTIVE_DPI)` ile. Birincil monitör varsayımı yoktur; negatif koordinatlar (ana monitörün solunda / üstünde ekran) olduğu gibi kullanılır.
- Her pencere **tam olarak bir monitörün çalışma alanıdır**: komşu monitöre taşmaz, görev çubuğu her monitörde açıkta kalır. Boş alanlı, adı yinelenen veya bir öncekiyle örtüşen (çoğaltılmış ekran) girdiler atılır. En çok 8 pencere açılır.
- Monitör okunamazsa tam boyutlu pencere **açılmaz**; normal boyutlu pencereye düşülür (ekranı kaplamayan yön).
- Yerleşim kuralı saf bir işlevdir (`layout::plan`): var olan pencereler ve hedefler karşılaştırılır; çıktı **önce oluştur, sonra taşı, en son yok et** sırasındadır. Hedef boş değilken küme hiçbir an boş kalmaz → düzen değişikliği "ekran kapandı" sayılmaz, **süreç yeniden başlamaz**.
- Pencere anahtarı monitörün aygıt adıdır: çözünürlük, ölçek, konum veya ana monitör değişince **aynı pencere taşınır**; monitörü kalmayan pencere **yok edilir** (gizlenmez; erişilemeyen pencere bırakılmaz).
- Taşıma `SetWindowPos(SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER)` iledir: sıra (Z) ve odak değişmez; pencere öne getirilmez. İş akışı her `SetWindowPos` çağrısında bu bayrakları ve odak alan çağrıların yokluğunu denetler.

### 24.4 Ekran değişikliklerinin algılanması

| Kaynak | Ne zaman | Davranış |
|---|---|---|
| `WM_DISPLAYCHANGE` | çözünürlük, monitör ekleme/çıkarma, ana monitör, yön | işaret konur; sonraki UI adımında (≤ 200 ms) düzen yeniden okunur, yönetilen pencereler **yeniden yerleştirilir** |
| `WM_SETTINGCHANGE` | çalışma alanı (görev çubuğu konumu / boyutu / otomatik gizleme), diğer sistem ayarları | aynı |
| `WM_DPICHANGED` | pencerenin monitöründe ölçek değişti / pencere başka ölçekli monitöre geçti | tam boyutlu pencerede aynı; normal pencere Windows'un önerdiği dikdörtgene alınır |
| 2 sn'lik yoklama | ileti kaçarsa | yalnız **fark** uygulanır |

- Pencere yordamı yalnız bir atomik işaret koyar; sayım ve taşıma UI adımında yapılır. UI iş parçacığı bu iş için dosya sistemine dokunmaz ve kayıt yazmaz (yeniden yerleşim kaydı `surface_layout`, sorgu iş parçacığında yazılır) — §22'deki kurallar korunur.
- Bildirimle gelen yerleşimde pencerenin **gerçek** konumu hedefle karşılaştırılır (Windows pencereyi başka monitöre taşımış olabilir). Yoklamada yalnız hedef farkı uygulanır: kullanıcının başlık çubuğundan taşıdığı pencereyle "kavga" edilmez (bu aşama kullanım kısıtlaması değildir).

### 24.5 DPI

- Ekran süreci **Per-Monitor v2** DPI farkındadır (`SetProcessDpiAwarenessContext`; `win32::start` içinde, pencere oluşturulmadan önce). Koordinatlar gerçek pikseldir; başlık çubuğu ve kapatma düğmesi her monitörün ölçeğinde Windows tarafından çizilir. `activity`, `bridge` ve tek seferlik komutlar pencere oluşturmaz; farkındalıkları değişmedi.
- Tam boyutlu görünümde yazı yüksekliği pencere yüksekliğiyle orantılıdır; **alt sınırlar monitörün DPI'ıyla ölçeklenir** (`layout::full_font_px`): küçük ama yüksek ölçekli ekranda metin, geri sayım ve yardım satırı okunabilir kalır.
- Normal pencere açıldığı monitörün ölçeğine getirilir (520×300 × ölçek) ve aynı sistem yazı tipi ölçekli çizilir; %100'de görünüm E.6A ile aynıdır.
- **E.6B.1'e göre fark:** önceki ikililerde süreç DPI farkında değildi; %125 ekranda Windows koordinatları sanallaştırıyor ve çizimi büyütüyordu. Lenovo L1/L2 sonuçları o davranışla alındı; E.6B.2 ikilileriyle yeniden ölçülmelidir.

### 24.6 Monitör benzetimi (yalnız DEV/CI)

CI runner'ında tek sanal ekran vardır. `--dev-surface-display-file` verilirse monitör listesi bir metin dosyasından okunur (`ad sol üst genişlik yükseklik dpi [primary]`; `none` = monitör yok). Dosyayı yalnız `surface-dev-flags` iş parçacığı okur (UI iş parçacığı okumaz). Dosya yoksa veya bozuksa **gerçek** monitörler kullanılır. Benzetim yalnız **monitör listesinin kaynağını** değiştirir; pencereler, Win32 çağrıları, süreçler, watchdog'lar ve süreler gerçektir. Benzetimle kanıtlanan: yerleşim kuralları ve yaşam döngüsü. Benzetimle **kanıtlanmayan**: Windows'un gerçek ikinci monitörde gönderdiği iletilerin sırası, gerçek ölçekte çizim, tak-çıkar sırasında Windows'un pencereleri kendiliğinden taşıması.

### 24.7 Fail-open ve yaşam döngüsü (değişmeyenler)

- Eşikler **değişmedi**: UI takılması 3 sn, kalp atışı 3 sn, kanıt kaybı 5 sn, gözetmen sessizliği 5 sn; süreç içi watchdog 5,5 / 7 sn; görünmezlik hedefi 10 sn.
- Agent / `activity` gözetmeni / `surface` süreç ayrımı, Job Object, sunucu kimliği doğrulaması (§20), DEV dosyası ve tekrar oynatma koruması değişmedi. IPC'de yeni komut yok.
- Kullanım süresi ölçümü `activity` sürecindedir; ekran süreci ve yerleşim onu etkilemez.
- **Birlikte donma (§21, §23.1):** karar ve sınırlar aynıdır; yeni garanti **yoktur**. Gözetmen ve ekran süreci birlikte donarsa pencereler kalır — artık **her monitörde bir tane**. Kurtarma yolları aynıdır (pencereler en üstte değildir; süreçlerden birini sonlandırmak hepsini kaldırır); birden çok pencereyle bu senaryo **ölçülmedi**.

### 24.8 Ölçümler (Windows CI, [51427058350](https://github.com/mehmetakarim/Kindora/actions/runs/51427058350); tek çalıştırma, dağılım değildir)

Runner: tek sanal ekran, 1024×768, çalışma alanı 1024×728, %100. İki pencereli satırlar **benzetilmiş** iki monitörle (614×728 @120 + 410×728 @96), "gerçek" yazan satırlar Windows'un kendi bildirimiyle ölçüldü. E.6B.1 sütunu §23.5'teki tek pencereli değerlerdir.

| Durum | E.6B.2 (iki pencere) | E.6B.1 (tek pencere) |
|---|---|---|
| Açılma (agent uyguladıktan sonra) | 893 ms, iki pencere birlikte | 283–1 314 ms (dayanıklılık) |
| Monitör çıkarıldı → penceresi kalktı / eklendi → pencere açıldı | 234 ms / 204 ms; aynı süreç | — |
| Ana monitör değişti → pencereler monitörlerini izledi | 172 ms | — |
| Çözünürlük + ölçek + çalışma alanı (benzetim) | 188 ms | — |
| **Gerçek** çalışma alanı değişikliği (`WM_SETTINGCHANGE`) | 161 ms | — |
| **Gerçek** çözünürlük değişikliği 1024×768 → 800×600 (`WM_DISPLAYCHANGE`) | 343 ms | — |
| Kullanıcı pencerelerden **birini** kapattı → hepsi kalktı | 7 ms; 8 sn yeniden açılmadı | 6 ms |
| Süre doldu (agent `FREE`) | son tarihten 1 506 ms sonra | 1 771 ms |
| DEV `release` | 1 064 ms (agent yoklamasına denk geldi; üst sınır ≈ 5 sn + 1 sn) | 5 142 ms |
| Agent durdu | `AGENT_STOP`'tan 1 097 ms sonra; yeniden başlayınca 8 sn açılmadı | 951 ms |
| UI gerçekten takıldı (4 sn; iki pencere de yanıtsız) | 3 294 ms (dış watchdog, eşik 3 000 ms); 1 505 ms sonra iki monitörde yeniden | 3 316 ms |
| Ekran sürecinin bütün iş parçacıkları dondu | 2 833 ms (gözetmen) | 2 789 ms |
| Ekran süreci çöktü | < 20 ms; 2 337 ms sonra iki monitörde yeniden | 4 ms |
| Gözetmen dondu | 5 086 ms (ekran süreci kendisi çıktı) | 5 052 ms |
| Gözetmen sonlandı | 39 ms (Job Object) | 31 ms |
| Güvenilmeyen durumlar, üç pencere (betikli kaynak; `surface_window.rs`) | 808–1 028 ms | 994–1 015 ms |
| Tek süreçte 22 düzen değişikliği | 0 çıkış, 0 öldürme, 0 watchdog eylemi; en uzun UI adım aralığı 275 ms | — |
| İkisi birlikte dondu (birden çok pencere) | **ölçülmedi** | kalkmaz (§23.1) |

Dayanıklılık: üç bağımsız 60 dakikalık çalıştırma (iki benzetilmiş monitör, her döngüde bir monitör çıkarılıp eklendi; toplam 72 düzen değişikliği) — enjekte edilmemiş watchdog sonlandırması 0, 500 ms'yi aşan UI adım aralığı 0, en uzun aralık 450 ms; E.6B.1 ile aynı düzeyde. Tablo: [docs/tasks.md](../tasks.md) E.6B.2 bloğu.

Pencere sayısı fail-open sürelerini değiştirmedi: karar tek, süreler aynı mekanizmalara (agent yoklaması, kalp atışı, eşikler) bağlı.

### 24.9 Açık riskler, sağlanmayan garantiler ve geçiş koşulları

- **Gerçek çoklu monitör sınanmadı.** CI'da ikinci monitör benzetimdir. Windows'un gerçek tak-çıkar sırasında pencereleri kendiliğinden taşıması, ileti sırası, monitörler arası geçişte `WM_DPICHANGED`, dikey / üst-alt düzen, ikiden çok monitör: NOT RUN.
- **Gerçek %125 / %150 ölçek sınanmadı.** DPI değerleri benzetildi; Per-Monitor v2 farkındalığı CI'da yalnız "ayarlandı" olarak doğrulandı (çizim %100'de). Metnin gerçek ölçekte okunabilirliği, başlık çubuğu ve kapatma düğmesinin boyutu: NOT RUN.
- Per-Monitor v2 farkındalığı E.6B.1 kiplerini de etkiler (koordinatlar artık gerçek piksel). CI'da tek monitör regresyonu geçti; Lenovo'da %125 ekranda yeniden ölçülmelidir.
- **Birlikte donma:** garanti yok (§24.7); pencere sayısı kadar ekran kaplanır. Çok pencereli ölçüm yok.
- Otomatik gizlenen görev çubuğu (çalışma alanı tüm ekrandır; pencere görev çubuğunun açılacağı kenarı da kaplar, pencere en üstte olmadığı için görev çubuğu üste gelir — **sınanmadı**), tam ekran oyun / video, uzak masaüstü, ekranın kapanıp açılması (uyku, kapak): NOT RUN.
- Sekizden çok monitörde fazlası pencere almaz (kayda geçer).
- Yoklama kullanıcının taşıdığı pencereyi geri almaz; bu bilinçli bir seçimdir ve `TOPMOST` / kısıtlama aşamasında (E.6B.3+) yeniden ele alınmalıdır.
- OBS-016'nın tarihsel kök nedeni kanıtlanmamıştır (§22.5); bu aşama onu değiştirmez.

**Geçiş koşulları (hiçbiri bu aşamada yerine getirilmedi sayılmaz):**

| Adım | Koşul |
|---|---|
| `main` birleştirmesi | **Yapıldı (2026-12-24, kullanıcı onayıyla; §24.10).** Koşul şuydu: kullanıcının açık onayı. Teknik ön koşul karşılandı (dalda CI PASS). §23.7 uyarınca E.6B.1'in gerçek konsol kabulü tamamlanmadan E.6B.2 "kabul edildi" **sayılmaz**; birleştirme yalnız kodu taşır (bayraklar varsayılan kapalı) |
| Lenovo'da E.6B.2 denemesi | Ayrı açık onay; kurulumdan hemen önce onay; yedek ve geri alma yolu hazır ([plan](../plans/p1e6b1-lenovo-kabul.md); araçlar ve paket rehberi artık `main`'de, §24.10); E.6B.1'in açık kalan senaryoları (birlikte donma, gerçek oturum kapatma, diğer kurtarma senaryoları) ya tamamlanmış ya da NOT RUN olarak açıkça kabul edilmiş olmalı |
| E.6B.2 nihai kabulü | Gerçek iki monitörde (2560×1600 @%125 + 1920×1080 @%100): monitör başına pencere, görev çubukları açık, taşma yok; ikinci monitörü çıkar/tak; ana monitörü değiştir; ölçek ve çözünürlük değiştir; her monitörde Alt+Tab / Görev Yöneticisi / Ctrl+Alt+Del / X; serbest bırakma ve süre dolması bütün ekranlarda |
| E.6B.3 (`TOPMOST`) | Başlamadı; §21.4'teki üçüncü gözetim kararı ve ayrı onay |

### 24.10 `main` birleştirmesi ve Windows test paketi (2026-12-24)

Kullanıcı onayıyla `wp-e6b2` (`0f521d9`) ve `wp-lenovo-l0` (`38a9820`) `main`'de birleştirildi. Bu bir **kod ve araç taşımasıdır**; hiçbir kabul durumunu değiştirmez.

- **Varsayılan davranış aynı.** Kısıtlama özelliği yalnız `--dev-restriction` ile, ekran yalnız `--dev-restriction-surface` ile, monitör başına pencere yalnız ek `--dev-surface-all-monitors` ile açılır. Bayraksız ve `--dev-surface-full-size` kipleri korunur. Yeni şema geçişi yoktur (şema v2 değişmedi).
- **Lenovo araçları** (`packaging/p1e6b1-lenovo/`) ve sentetik doğrulamaları (`ci/p1e6b1-lenovo-tools.ps1`, `windows-lenovo-l0`) `main`'e alındı: paketle dağıtılan yedek / geri dönüş betiklerinin her `main` commit'inde sınanması için. Geçici dalın kendisi ve çalıştırma çıktıları taşınmadı.
- **Test paketi** `Kindora-P1E6B2-Windows-x64` (`windows-p1e6b2-package`; yalnız Actions artifact, prerelease değil): üç EXE, P1.D kurulum betikleri (değişmedi), dört Lenovo aracı, [güncelleme ve geri dönüş rehberi](../../packaging/p1e6b2/README-TEST-TR.md).
- **Güncelleme yolu** (rehber §2): DEV kapat (G-A) → soğuk yedek → `install-kindora-test.ps1` → DEV'i geçişsiz aç. Paket yüklenmeden önce bu sırayla sınanır ([ci/p1e6b2-package-update.ps1](../../ci/p1e6b2-package-update.ps1)): şema v2 verisi korunur, geçiş ve agent yedeği oluşmaz, varsayılan kipte tek normal pencere, `--dev-surface-all-monitors` ile çalışma alanı kadar pencere, G-A ve G-C geri dönüşü.
- **Sınır:** bu sınama sentetik veriyle, tek sanal ekranda ve aynı ikililerin üzerine güncellemeyle yapılır. Lenovo'daki E.6B.1 ikililerinin üzerine güncelleme, gerçek veritabanı, ikinci fiziksel monitör ve %125 ölçek: **NOT RUN**.
- Lenovo kurulumu **onaylı değildir**; yukarıdaki tablonun ikinci satırı geçerlidir. §23.7 (E.6B.1 nihai kabul şartı) değişmedi. E.6B.3 başlamadı.

## 25. P1.E.7 — Masaüstünde salt okunur kısıtlama durumu (2026-12-25)

Kullanıcı talimatı: "Mevcut Tauri + Vue masaüstü uygulamasına gerçek Agent verilerini gösteren salt okunur kısıtlama durumu arayüzü ekle." E.6B.1 ve E.6B.2'nin açık kalan gerçek cihaz senaryoları bu görevin ön koşulu **yapılmadı** (kullanıcı kararı; §25.6). `TOPMOST`, oturum kilidi, yeni DEV turu, Supabase, Flutter, uzaktan yönetim ve yeni şema geçişi kapsam dışıdır.

### 25.1 Veri yolu (yeni komut, yeni kaynak, yeni yazma yolu yok)

`agent → GET_RESTRICTION / GET_SCREEN_TIME → kindora-helper bridge → masaüstü Rust (view.rs) → agent-state olayı → Vue`.

- Köprü anlık görüntüsü `restriction` alanını E.5B'den beri taşıyordu (§17); masaüstü bunu atıyordu. E.7 yalnız bu alanı **kullanır**. IPC komut listesi (altı komut), köprü isteği (yalnız `refresh`), helper politikası ve Tauri komutları (`get_agent_state`, `refresh_agent`) değişmedi.
- Masaüstü kısıtlamayı uygulayamaz, uzatamaz, kaldıramaz; DEV denetim dosyasına dokunmaz. Durum kartında hiçbir denetim (düğme, bağlantı, girdi) yoktur.
- Kısıtlama **ekranı masaüstünde yeniden oluşturulmadı.** Ekran hâlâ bağımsız `kindora-helper surface` sürecidir (§19); masaüstü kapalıyken de çalışır, masaüstü açıkken ikinci bir ekran oluşmaz.

### 25.2 Doğrulama (iki katman, ikisi de "serbest"e düşmez)

| Katman | Kural |
|---|---|
| Rust (`RestrictionView::from_bridge`) | Agent yanıtı `RestrictionStatus::validate` ile yeniden denetlenir (sürüm, `active` ↔ `RESTRICTED` tutarlılığı, kod biçimi, kalan süre 1 ms … 30 dk). Tutarsız yanıt `UNAVAILABLE` + neden kodu olur. Alanı göndermeyen eski helper `UNSUPPORTED`. Ön yüze yalnız durum, kod, kalan süre ve hesap anı gider; istek numarası, dönem etiketi ve son tarih **gitmez** |
| TypeScript (`agent/validate.ts`) | Her olay yükü çalışma zamanında denetlenir. Üst düzey biçim bozuksa hiçbir agent verisi gösterilmez (önceki değer de ekranda bırakılmaz). Bağlı olmayan görünümde agent bilgisi, kullanım süresi ve kısıtlama zorla boşaltılır. Bozuk kullanım süresi gösterilmez (sayı uydurulmaz); bozuk kısıtlama `UNAVAILABLE` olur |

Bağlantı koptuğunda (`disconnected` / `unauthorized`, helper çıkışı veya yokluğu) son bilinen kısıtlama ve kullanım süresi ekrandan kalkar; yeniden bağlanınca agent'ın **yeni** değeri gösterilir.

### 25.3 Beş durumun gösterimi

| Durum | Çocuğa gösterilen | Not |
|---|---|---|
| `FREE` | "Her şey yolunda!" · "Şu anda mola yok." | |
| `RESTRICTED` | "Mola zamanı! Biraz dinlenebilirsin." + "Molanın bitmesine 02:35 kaldı." | Filiz aynı cümleyi sessiz modda da söyler |
| `DISABLED` | "Mola ekranı bu bilgisayarda kapalı." | Varsayılan kurulumun durumu budur |
| `UNSUPPORTED` | "Bu Kindora sürümü mola bilgisini göstermiyor." | Eski agent / eski helper |
| `UNAVAILABLE` | "Kindora bağlantısı geçici olarak kullanılamıyor." | "Mola yok" anlamına gelmez; kullanım süresi varsa gösterilmeye devam eder |
| Bağlantı yok | Aynı başlık; kullanım süresi ve mola bilgisi **gösterilmez** | Agent kapalıyken sahte veri yok |

Ayrıca: "Bugün bilgisayarını 1 saat 24 dakika kullandın." ve etkinlik cümlesi (`ACTIVE` → "Kindora şu anda kullanımını takip ediyor."; boşta / kilitli / uyku / ölçülemiyor için ayrı cümleler). Çocuk tarafında danger tonu yok; durum renge ek olarak kelime ve ikonla anlatılır. Tanılama kodları yalnız "Teknik tanılama" sekmesinde görünür.

### 25.4 Kalan süre gösterimi

- Kaynak: agent'ın son geçerli anlık görüntüsündeki `remaining_ms` (`computed_at_ms` anında).
- İki anlık görüntü arasında (köprü 2 sn'de bir yoklar) gösterim yerel saatle yumuşatılır. Bu **yalnız görseldir**: agent'ın değerini asla aşmaz, en çok 10 sn ilerler (`RESTRICTION_STALE_MS`), sonra dondurulur ve "Kalan süre güncelleniyor…" yazılır.
- Masaüstü kısıtlamanın bittiğine **kendi karar vermez**: gösterim 0'a inerse "Molan bitmek üzere." yazılır, durum `RESTRICTED` kalır; yalnız agent'ın yeni anlık görüntüsü durumu değiştirir. Saat ileri / geri atlarsa değer agent'ınkinde kalır.

### 25.5 Kayıt ve gizlilik

- Masaüstü kaydına yalnız durum geçişi yazılır: `event=restriction_view state=<durum> detail=<kod>` (her anlık görüntüde değil, değişince). Kalan süre, kullanım süresi, istek numarası yazılmaz; Windows CI bunu kayıt üzerinde denetler.
- Ön yüz konsola veri yazmaz (Vitest ile denetlenir); analitik veya ağ çağrısı yoktur (CSP `connect-src` yalnız Tauri IPC).

### 25.6 Açık riskler ve sağlanmayan garantiler

- **Windows'ta görünüm sınanmadı.** CI gerçek pencereyi açar ve durumu kayıt üzerinden doğrular; metnin, yerleşimin ve %125 / %150 ölçeğin gerçek WebView2 penceresindeki görünümü NOT RUN (macOS'ta tarayıcıda 720 px genişlikte taşma olmadığı ölçüldü — Windows kanıtı değildir).
- Gösterilen durum en çok bir yoklama aralığı + bir motor adımı (~3 sn) eskidir (§17). Kısıtlama bittikten sonra kart en çok bu kadar süre "Mola" gösterebilir.
- Masaüstü köprüsü yedek raporlayıcıdır; arka plan helper'ı yokken masaüstünün kapatılması ölçümü durdurur (P1.D'den beri aynı).
- Metinler geçicidir; nihai Filiz tasarımı ve ebeveyn onaylı dil değildir. "Mola" kelimesi DEV kısıtlamasını anlatır; gerçek mola politikasıyla (P1.C `BREAK_DUE`) bağı yoktur — iki kart ayrı kaynaklardan beslenir ve aynı anda farklı şeyler söyleyebilir.
- Kısıtlama özelliği hâlâ yalnız `--dev-restriction` ile açılır; varsayılan kurulumda kart `DISABLED` gösterir.
- E.6B.1 nihai kabulü (§23.7) ve E.6B.2 nihai kabulü (§24.9) **değişmedi**; Lenovo operatör bildirimi: [plan §2B](../plans/p1e6b1-lenovo-kabul.md).

