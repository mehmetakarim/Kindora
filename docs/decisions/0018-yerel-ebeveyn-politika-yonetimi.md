# ADR-0018 — Yerel ebeveyn politika yönetimi: kapılı dosya isteği, ayrı politika deposu, agent önizlemesi

- **Tarih:** 2026-12-25
- **Durum:** **Önerildi — P2.A'da uygulandı (dal `wp-p2a`)**. `main` birleştirmesi ve kabul kullanıcı kararıdır. Lenovo'da çalıştırılmadı.
- **Karar türü:** Teknik uygulama yöntemi
- **İlgili belgeler:** [ADR-0017](0017-yerel-sure-politikasi-motoru.md) (politika modeli ve değerlendirme — değişmedi), [ADR-0014](0014-yerel-kullanim-suresi-motoru.md) (DEV politika dosyası), [ADR-0016](0016-yerel-kindora-kisitlamasi-poc.md) (DEV denetim dosyasının güven denetimleri), [ADR-0012](0012-mevcut-windows-hesabinda-calisma.md), [ADR-0013](0013-masaustu-kabugu-helper-koprusu.md), [ADR-0008](0008-cihaz-kimligi-ve-eslestirme.md), [TASK-013](../tasks.md)

## Bağlam ve problem

Ebeveynin süre kurallarını düzenleyebileceği ilk arayüz gerekiyor. Kısıtlar:

- Güvenilir ebeveyn kimlik doğrulaması **yoktur** (eşleştirme ve sunucu kimliği: ADR-0008, henüz uygulanmadı).
- Çocuk ve ebeveyn aynı Windows hesabını kullanabilir (ADR-0012). Aynı hesaptaki sıradan bir süreç ebeveyn yetkisi kazanmamalıdır.
- DEV politika dosyası (`kindora-dev-policy.json`) ebeveyn yönetiminin veri kaynağı yapılmamalıdır.
- P1.F politika motoru yeniden yazılmamalı; arayüzde ikinci bir motor olmamalıdır.
- Politika değerlendirme ile uygulama ayrı kalmalı; kısıtlama otomatik uygulanmamalıdır.

## Değerlendirilen seçenekler

1. **IPC'ye politika yazma komutu.** Reddedildi: agent, aynı hesapta çalışan çocuk arayüzü ile ebeveyn arayüzünü ayırt edemez (ikisi de aynı helper üzerinden gelir). Yetki için istemci belirteci incelemesi ya da paylaşılan bir sır gerekirdi; ikisi de bu aşamada doğrulanmış değildir. "IPC'de kural yazma komutu yoktur" kuralı (ADR-0014) korunur.
2. **PIN / parola ekranı.** Reddedildi: ebeveyn kimliği kanıtlamaz, yeni bir sır saklama ve deneme sınırlama problemi getirir; güçlü yetkilendirme gibi sunulamaz.
3. **Seçilen:** yazma, agent'ın kurulum klasörüne bırakılan bir **istek dosyasıyla** yapılır. Klasöre yalnız yönetici yazabilir; agent dosyayı var olan güven denetimlerinden geçirir, doğrular ve uygular. Yol, agent'ta varsayılan kapalı bir **DEV kapısının** arkasındadır.

## Karar

### 1. Yetki modeli ve dürüst sınırı

| | |
|---|---|
| Yazabilen | Agent klasörüne (`Program Files\…`) yazma izni olan süreç: yönetici olarak çalıştırılan panel. |
| Yazamayan | Yönetici olmayan her süreç — çocuk arayüzü, standart kullanıcı, yükseltilmemiş panel. İşletim sistemi yazmayı reddeder. |
| Agent'ın denetimi | Klasör ve dosya için sahip + DACL (yalnız SYSTEM / Administrators / TrustedInstaller yazabilir), yeniden ayrıştırma noktası, sabit bağlantı ve gerçek yol denetimleri — DEV kısıtlama denetim dosyasıyla **aynı kod** (`restriction_control::load_bytes`). |
| Kapı | Agent `--dev-parent-policy` ile başlatılmadıysa istek dosyası **okunmaz**, politika deposu **açılmaz**. Varsayılan kurulumda kapalıdır. |

**Bu, ebeveyn kimlik doğrulaması değildir.** Bu bilgisayarda yönetici olan herkes — çocuğun hesabı yöneticiyse çocuk da — kuralları değiştirebilir (ADR-0012). Kapı bu yüzden DEV'dir ve üretimde açılmaz. Panel bunu ekranda açıkça söyler; kapı kapalıyken salt okunurdur.

Güvenilir yazma yolu ayrı bir uygulama kapısına bağlıdır: ebeveyn kimliğiyle yetkilendirilmiş sunucu kararı (ADR-0008, ADR-0009). O geldiğinde aynı `PolicyRules` belgesi başka bir yetkili kaynaktan (`updated_by`) gelir; depo, doğrulama, önizleme ve arayüz değişmez.

### 2. Veri modeli (sunucuyla uyumlu)

`ipc_protocol::policy_admin`:

- **`PolicyRules`** — ADR-0017 kuralları: `daily_limit_secs`, isteğe bağlı `weekday_limit_secs` / `weekend_limit_secs`, `allowed_hours`, `schedule`, mola ve uyarı süreleri. DEV dosyasıyla **aynı doğrulama** (`Policy::from_rules`).
- **`ManagedPolicyMeta`** — `policy_id` (ilk kayıtta agent'ın ürettiği 128 bit), `revision` (her uygulanan değişiklikte +1), `device_id` / `child_id` (yerel kapsamda boş; eşleştirmeyle dolacak), `updated_at_ms`, `updated_by` (yetkili yol; bugün yalnız `DEV_ADMIN_FILE`).
- **`PolicyChange`** — denetim kaydı: an, istek kimliği, sonuç, hata kodu, önceki ve yeni sürüm, yetkili yol.

### 3. Saklama: ayrı dosya, geçiş yok

Yönetilen politika ve geçmişi **ayrı** bir SQLite dosyasındadır: agent veri klasöründe `kindora-policy.db` (kendi şeması v1).

- Kullanım veritabanı (`kindora.db`) **değişmez**: şeması, tabloları ve verisi aynıdır; geçiş yoktur. Eski ikililer yeni dosyayı görmez.
- Tablolar: `managed_policy` (tek satır), `policy_meta` (son işlenen istek kimliği), `policy_changes` (ekleme yapılan denetim kaydı; en çok 500 satır).
- Bozuk ya da daha yeni şemalı dosya **silinmez ve üzerine yazılmaz**: kapı `UNAVAILABLE` olur, önceki kaynaklara (DEV dosyası / varsayılan) dönülür.
- Yönetilen politika DEV politika kaydına (`policy_state`) yazılmaz.

### 4. İstek ve uygulama

İstek dosyası: `kindora-parent-policy-request.json` (en çok 4096 bayt, bilinmeyen alan reddedilir).

```json
{ "kind": "kindora-parent-policy-request", "format_version": 1,
  "request_id": 1798300000001, "base_revision": 3, "rules": { "…": "PolicyRules" } }
```

Agent dosyayı 3 sn'de bir denetler ve sırayla uygular (`policy_admin::Manager`):

1. **Tekrar koruması:** `request_id` son işlenenden büyük değilse yok sayılır.
2. **Eşzamanlı düzenleme:** `base_revision` güncel sürümle eşleşmezse `REJECTED_CONFLICT`.
3. **Doğrulama:** P1.F kuralları; geçersizse `REJECTED_INVALID` + hata kodu.
4. **Atomik kayıt:** yeni politika, denetim kaydı ve son istek kimliği **tek SQLite işleminde** yazılır. Yazılamazsa `FAILED_STORE`; hiçbir şey değişmez ve aynı istek sonraki denetimde yeniden denenir.
5. **Yürürlük:** yalnız kayıt başarılıysa motorun politikası değişir.

Her başarısızlıkta **önceki politika aynen sürer**. Güvenilmeyen ya da ayrıştırılamayan dosya `REJECTED_UNTRUSTED` / `REJECTED_INVALID` olarak (istek kimliği 0) bir kez kaydedilir; aynı hata her denetimde yinelenmez. Olaylar ayrıca yaşam döngüsü kaydına düşer (`PARENT_POLICY_GATE`, `PARENT_POLICY_APPLIED`, `PARENT_POLICY_REJECTED`).

Öncelik (kapı açıkken): yönetilen politika → DEV dosyası → yerleşik varsayılan. Kapı kapalıyken yönetilen kayıt kullanılmaz.

### 5. IPC: yalnız okuma

| Komut | İşlev |
|---|---|
| `GET_POLICY` | Yürürlükteki kurallar (normalleştirilmiş), kaynak, yazma kapısının durumu, yönetilen politikanın kimliği ve sürümü, son istek sonucu, son 5 geçmiş kaydı. |
| `PREVIEW_POLICY` | Bir taslağı doğrular ve **agent'taki P1.F değerlendirmesiyle**, bugünün gerçek kullanımı ve mola durumuyla hesaplar. Hiçbir şeyi kaydetmez, uygulamaz, kayda geçirmez. |

Politika yazan komut yoktur. Protokol sürümü değişmedi; en büyük iletiler 4 KiB sınırının içindedir (testle). Çocuk arayüzünün köprüsü bu komutları göndermez; tek isteği hâlâ `refresh`'tir. Komutlar kapı kapalıyken de çalışır: panel salt okunur görünüm ve "ne olurdu" önizlemesi sunar.

Yeni `PolicySource::ParentLocal` değeri yalnız yönetilen politika yürürlükteyken gönderilir; eski helper / masaüstü bu değeri tanımaz (yalnız kapı açık kurulumlarda etkiler).

### 6. Masaüstü: ebeveyn kipi

- `kindora-desktop --parent` ayrı bir kiptir; bayraksız çalıştırma her zaman çocuk arayüzüdür. Kip bir **görünüm** seçimidir, yetki değildir.
- Okuma ve önizleme, helper'ın salt okunur tek seferlik komutlarıyla yapılır (`kindora-helper policy`, `policy-preview`); masaüstü agent'a yine doğrudan bağlanmaz (ADR-0013).
- Kaydetme: Rust tarafı istek dosyasını helper'ın (agent'ın) klasörüne geçici dosya + yeniden adlandırma ile yazar. Yazma izni yoksa `write_denied` döner; yetki yükseltme denenmez.
- Çocuk kipinde ebeveyn komutları `not_parent_mode` ile reddedilir. Çocuk arayüzünde politika değiştiren hiçbir denetim yoktur.
- Kayda yalnız sonuç kodu yazılır; kurallar yazılmaz.
- Ayrı bir ebeveyn uygulaması (mimari A.2) hedefi değişmedi; bu kip onun yerel ön dilimidir.

### 7. Panel

Tek sayfa, Türkçe: genel bakış, günlük kullanım (hafta içi / hafta sonu), izin verilen saatler, haftalık çizelge, mola düzeni, önizleme, politika özeti ve değişiklik geçmişi.

- Form yalnız `PolicyRules` üretir. Limitin dolup dolmadığı, saatin izinli olup olmadığı gibi kararlar **yalnız** agent'ın önizlemesinden okunur; arayüzde politika motoru yoktur. Girdi "düzeltilmez" — geçersiz değer agent'ta reddedilir ve hata olarak gösterilir.
- Kaydetme iyimser değildir. Durumlar: Hazır · Gönderiliyor · Cihaz yanıtı bekleniyor · Uygulandı · Başarısız · Doğrulanamadı. "Uygulandı" yalnız agent'ın sonucuyla gösterilir; 15 sn içinde sonuç gelmezse "Doğrulanamadı" (başarı ya da başarısızlık değil).
- Çakışmada güncel kurallar yüklenir, ebeveynin taslağı korunur.
- Demo (tarayıcı) kaynağı açıkça işaretlidir; örnek değerleri gösterir, politika değerlendirmez ve hiçbir kuralı uygulamaz.

## Sonuçlar

- Olumlu: yazma yolu var olan, Windows'ta sınanmış güven denetimlerine dayanır; IPC'ye yazma yüzeyi eklenmedi; kullanım verisi ve şeması korunur; her değişiklik denetlenebilir; önizleme tek motorla hesaplanır.
- Olumsuz / sınır:
  - **Ebeveyn kimliği doğrulanmaz.** Yönetici hesaplı bir çocuk kuralları değiştirebilir; bu yalnız kayıttan görülür.
  - Kaydetmek için panelin yönetici olarak çalıştırılması gerekir.
  - Kapı varsayılan kapalıdır; üretim kurulumunda panel salt okunurdur.
  - Kurallar hâlâ **uygulanmaz** (ADR-0017 §6): limit dolunca ya da izinli saat dışında kullanım engellenmez.
  - Geçmişin tamamı depodadır; arayüz son 5 kaydı gösterir.
  - Uyarı süreleri ve boşta kalma eşiği panelde düzenlenmez (mevcut değerler korunur).

## Doğrulama

Sonuçlar ve çalıştırma bağlantıları: [TASK-013](../tasks.md). macOS testlerinde istek dosyası kaynağı benzetimlidir; gerçek dosya güveni yalnız Windows CI'da sınanır. Panelin "Kaydet" düğmesinin Windows'ta uçtan uca tıklanması, panelin Windows'taki görünümü ve Lenovo: NOT RUN.
