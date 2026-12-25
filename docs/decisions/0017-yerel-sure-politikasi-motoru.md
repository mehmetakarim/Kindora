# ADR-0017 — Yerel süre politikası motoru: haftalık çizelge, izinli saatler, yalnız hesaplanan politika sonucu

- **Tarih:** 2026-12-25
- **Durum:** **Önerildi — P1.F'de uygulandı (dal `wp-f`)**. `main` birleştirmesi ve kabul kullanıcı kararıdır. Lenovo'da çalıştırılmadı.
- **Karar türü:** Teknik uygulama yöntemi
- **İlgili belgeler:** [ADR-0014](0014-yerel-kullanim-suresi-motoru.md) (ölçüm, gün, DEV politika dosyası — bu ADR onu genişletir, değiştirmez), [ADR-0016](0016-yerel-kindora-kisitlamasi-poc.md) (kısıtlama motoru; §25 masaüstü gösterimi), [ADR-0002](0002-supabase-sqlite-gorev-ayrimi.md), [ADR-0013](0013-masaustu-kabugu-helper-koprusu.md), [TASK-012](../tasks.md)

## Bağlam ve problem

P1.C (ADR-0014) tek bir günlük limit ve mola hatırlatması sağlıyordu; limit yalnız bilgilendirmeydi. P1.F'de ebeveynin ileride yönetebileceği kurallar gerekir: hafta içi / hafta sonu limitleri, izinli saatler, isteğe bağlı günlük çizelge, mola. Politika yerel ve çevrimdışı çalışmalı; sonuç **hesaplanmalı ve gösterilmeli**, kısıtlama otomatik uygulanmamalıdır. Mevcut ölçüm, SQLite şeması, IPC ve DEV kısıtlama davranışı korunmalıdır.

## Karar

### 1. Politika modeli

`screen-time::policy::Policy`, P1.C alanlarına ek olarak sabit boyutlu bir haftalık çizelge taşır (`screen-time::schedule::WeekSchedule`): 7 gün, her gün için isteğe bağlı iki kural.

| Kural | Anlam | Yoksa |
|---|---|---|
| `limit_secs` | O günün günlük limiti (60…86 400 sn) | Genel `daily_limit_secs` |
| `windows` | İzinli saat aralıkları: yerel duvar saati, `[başlangıç, bitiş)` dakika, sıralı, çakışmasız, günde en çok 4 | Saat kısıtı yok |

- `windows` boş liste ise o gün izinli saat yoktur. Gece yarısını aşan aralık iki güne bölünerek yazılır.
- Mola kuralları (aralık, süre, uyarılar) ve boşta kalma eşiği P1.C'deki gibidir.
- Yapı `Copy` ve sınırlıdır: bozuk veri en çok 7 × 4 aralık taşır.

### 2. Yapılandırma girişi (DEV dosyası) ve genişletilebilirlik

Tek giriş hâlâ agent klasöründeki `kindora-dev-policy.json` dosyasıdır (ADR-0014: `kind` + `dev_only: true`, bilinmeyen alan reddedilir, sürüm geri alınamaz, üretim yetkilendirmesi **değildir**). Yeni alanların hepsi isteğe bağlıdır; hiçbiri yoksa dosya P1.C biçimidir.

```json
{
  "kind": "kindora-dev-policy", "dev_only": true, "version": 7,
  "daily_limit_secs": 7200, "break_interval_secs": 1800, "break_duration_secs": 300,
  "first_warning_secs": 300, "final_warning_secs": 60, "idle_threshold_secs": 300,
  "weekday_limit_secs": 5400,
  "weekend_limit_secs": 10800,
  "allowed_hours": { "weekday": [["07:00", "08:00"], ["16:00", "20:00"]], "weekend": [["09:00", "22:00"]] },
  "schedule": { "wed": { "limit_secs": 3600 }, "sun": { "allowed_hours": [] } }
}
```

- Öncelik: `schedule.<gün>` → `weekday_*` / `weekend_*` → genel limit. Gün adları `mon`…`sun`; saatler `HH:MM`, bitiş için `24:00` geçerlidir.
- Herhangi bir kural geçersizse **dosyanın tamamı** reddedilir ve son geçerli politika sürer (`INVALID_KEPT_LAST`).
- IPC'de kural yazma komutu yoktur; çocuk arayüzü kuralları değiştiremez.
- **Genişletilebilirlik:** motor yalnız doğrulanmış `Policy` değerini görür; kaynağı `PolicySource` ile etiketlenir. Supabase / ebeveyn uygulaması geldiğinde aynı `Policy` başka bir kaynaktan (yetkilendirilmiş sunucu kararı) üretilir; değerlendirme ve arayüz değişmez. Bu görevde bulut entegrasyonu **yoktur**.

### 3. Saklama: SQLite şeması değişmedi

Yeni tablo, sütun veya geçiş **yoktur**; şema sürümleri aynıdır (`screen-time` v1, `restriction-store` v2).

- Son geçerli politika zaten `policy_state.policy_json` içinde kanonik JSON olarak saklanıyordu. Çizelge bu metne `schedule` alanı olarak eklenir.
- Çizelgesi olmayan politika P1.C ile **bayt bayt aynı** yazılır; eski ikili okumayı sürdürür.
- Çizelgeli kaydı eski ikili okuyamaz ve yok sayar (yerleşik varsayılana düşer; kısıtlama zaten uygulanmaz). Kullanım verisi etkilenmez.
- Politika sonucu saklanmaz; her ölçümde kayıtlı kullanım, mola durumu, saat ve politikadan yeniden hesaplanır. Bu yüzden yeniden başlatma sonucu değiştiremez.
- Sonuç geçişleri mevcut `lifecycle_events` tablosuna `POLICY_VERDICT` olarak yazılır.

### 4. Zaman kuralları

| Durum | Davranış |
|---|---|
| Kullanım sayımı | Yalnız `ACTIVE` süre limiti tüketir (monoton saat; ADR-0014). `IDLE`, `SESSION_LOCKED`, `SUSPENDED`, `UNKNOWN` tüketmez. |
| Gün | Limit ve gün kuralı, kullanımın yazıldığı **gün anahtarına** göre seçilir (hafta içi / hafta sonu dahil). |
| Gece yarısı | Yerel tarih ilerleyince yeni gün başlar; yeni günün kuralı ve sıfır kullanım geçerlidir. Uykuda geçen gece yarısı da aynıdır. |
| İzinli saatler | Her ölçümde yerel saatten (UTC + işletim sisteminin UTC farkı) yeniden hesaplanır. |
| Saat dilimi değişikliği | Yerel saat değişir, aralık yeniden değerlendirilir; gün `clock_adjusted` işaretlenir ve sonuç `CLOCK_ADJUSTED` ile işaretlenir. Kullanım toplamı değişmez. |
| Yaz saati | Günlük limit 23 / 25 saatlik günden etkilenmez. İleri alınan saatte kalan aralık yaşanmaz; geri alınan saatte aralık iki kez yaşanır ve ikisinde de izinlidir. "Aralığın bitmesine kalan" süre o gün geçiş anına kadar bir saat sapabilir. |
| Saat geri alınırsa (≤ 1 gün) | Gün anahtarı korunur: dolmuş bir günün yerine dünün hakkı açılmaz. |
| Saat geri + yeniden başlatma | **P1.F'de kapatıldı:** agent başlarken kayıtlı en son kullanım günü yerel tarihten tam 1 gün ilerideyse o günü kullanır (`day::starting_day`). Önceden yeniden başlatma dünün hakkını açıyordu. |
| Saat ileri alınırsa | Yeni gün başlar ve yeni hak açılır (**bilinen sınır**, ADR-0014); gün işaretlenir, sonuç `CLOCK_ADJUSTED` taşır. |
| Yeniden başlatma | Günlük kullanım ve mola durumu SQLite'tan yüklenir; limit sıfırlanmaz. Ani kapanmada en çok bir kayıt aralığı (15 sn) eksik sayılır. Mola geri sayımından kesinti süresi düşülür. |

### 5. Politika sonucu

`screen-time::evaluate::evaluate` saf bir işlevdir; çıktısı `ipc_protocol::PolicyEvaluation` olarak `GET_SCREEN_TIME` yanıtına isteğe bağlı `evaluation` alanıyla eklenir.

- **Sonuç (`verdict`), öncelik sırasıyla:** `OUTSIDE_ALLOWED_HOURS` → `DAILY_LIMIT_REACHED` → `BREAK_TIME` → `ALLOWED`.
- **Alanlar:** gün türü ve haftanın günü, yerel dakika, bugünün limiti / kullanımı / kalan hakkı, bugünün izinli aralıkları, aralığın bitmesine ya da sonraki aralığın başlamasına kalan süre (en çok 7 gün ileri aranır), `usable_now_secs` (kalan hak, sonraki mola ve aralık sonunun en küçüğü).
- **Mola bitince** `usable_now_secs` yeniden hesaplanır: tam bir mola aralığı ya da kalan günlük hak, hangisi küçükse.
- **`enforcement`** tek değerlidir: `DISPLAY_ONLY`.
- **`degraded`** sonucun güvenilirliğini azaltan durumları taşır: `STORAGE_NOT_PERSISTENT`, `STORAGE_RECOVERED`, `CLOCK_ADJUSTED`, `POLICY_FALLBACK`, `MEASUREMENT_UNKNOWN`.
- **Hatalı durumda güvenli davranış:** bozuk politika son geçerliyi (yoksa varsayılanı) korur; bozuk veritabanı kenara alınır ve bugünün kullanımı sıfırdan sayılır (eksik sayım yönü); açılamayan veritabanında sayaç bellekte tutulur. Hepsi `degraded` ile işaretlenir; hiçbiri kısıtlama üretmez.
- **IPC uyumluluğu:** alan isteğe bağlıdır. Eski agent göndermez; eski istemci bilinmeyen alanı yok sayar. Protokol sürümü değişmedi. En büyük yanıt 4 KiB ileti ve köprü satırı sınırlarının içindedir (testle).

### 6. Kısıtlama motoruyla ilişki: ayrı tutuldu, bağlanmadı

Politika motoru (`screen-time`) ile kısıtlama motoru (`restriction`, ADR-0016) arasında **çağrı yoktur**. Agent politika sonucunu yalnız hesaplar, kaydeder ve yayımlar.

- Varsayılan kurulumda kısıtlama motoru zaten kapalıdır (`--dev-restriction` yok). Açık olsa bile politika sonucu `RESTRICTION_APPLIED` üretmez; kısıtlama yalnız DEV denetim dosyasıyla başlar (ADR-0016 değişmedi).
- **Tasarlanan, uygulanmayan entegrasyon:** `evaluate::enforcement_advice` saf bir öneri işlevidir ve hiçbir yerden çağrılıp uygulanmaz. Sözleşmesi:
  - `ALLOWED` → öneri yok.
  - `degraded` boş değilse ya da değerlendirme tutarsızsa → öneri **verilmez** (fail-open).
  - `BREAK_TIME` → en çok mola geri sayımı kadar; `OUTSIDE_ALLOWED_HOURS` → en çok sonraki aralığa kadar; `DAILY_LIMIT_REACHED` → süre sınırı kısıtlama motorununkidir.
- İleride bağlanırsa: ayrı bir açık bayrak (varsayılan kapalı), kısıtlama motorunun kendi üst süre sınırı ve fail-open kuralları (ADR-0016) aynen geçerli kalır; öneri kısıtlamayı uzatamaz, yalnız isteyebilir. Bu ayrı bir karar ve ayrı bir görevdir.

### 7. Masaüstü: tek kart, tek kaynak

P1.E.7'deki durum kartı ile "Bugünkü kullanım" ve "Sıradaki mola" kartları **tek karta** birleştirildi (`KindoraStatusCard.vue`); iki eski bileşen kaldırıldı.

- Ana durum tek öncelik sırasıyla seçilir: bağlantı yok / hazırlanıyor / kapanıyor → agent'ın **uyguladığı** kısıtlama (`RESTRICTED`) → politika sonucu.
- Kartta: bugünkü kullanım, kalan hak, sıradaki mola, bugünkü izinli saatler, etkin mola ve geri sayımı. Her bilgi bir kez ve agent'tan gelir.
- Mola iki kaynaktan gelebilir (uygulanan kısıtlama ya da politika hatırlatması); kısıtlama varsa onun geri sayımı gösterilir.
- Kısıtlama motorunun kendi durumu (`DISABLED`, `UNSUPPORTED`…) çocuğun kartında başlık değildir; teknik tanılamada kalır. Durum bilinmiyorsa kartta kısa bir not çıkar.
- Değerlendirme iki katmanda doğrulanır (Rust `view.rs`, TypeScript `validate.ts`). Tutarsızsa gösterilmez (`policy_problem`), "izinli" sayılmaz; kullanım süresi gösterilmeye devam eder.
- Değerlendirme göndermeyen eski agent'ta sonuç aynı yanıtın üst düzey alanlarından türetilir; saat bilgisi uydurulmaz.
- Kart salt okunurdur: kural değiştiren, mola başlatan ya da bitiren denetim yoktur. Kayda yalnız sonuç adı ve hata kodu yazılır.
- Geri sayım agent'ın son anlık görüntüsüne dayanır; yerel saatle en çok 10 sn yumuşatılır (ADR-0016 §25 ile aynı kural).

## Sonuçlar

- Olumlu: kurallar çevrimdışı ve tek yerde değerlendirilir; şema ve IPC geriye uyumlu; sonuç her ölçümde yeniden türetildiği için yeniden başlatmaya dayanıklı; arayüzde çelişen kart kalmadı.
- Olumsuz / sınır:
  - Sonuç **uygulanmaz**; çocuk limit dolduktan ya da izinli saat dışında bilgisayarı kullanmaya devam edebilir.
  - Saati ileri almak yeni gün ve yeni hak açar (yalnız işaretlenir).
  - Yönetici hesabı DEV dosyasını değiştirebilir (ADR-0012); dosya üretim yetkilendirmesi değildir.
  - Tatil, okul dönemi, tarihe özel istisna ve "ödül süresi" modellenmedi.
  - Mola hâlâ P1.C hatırlatmasıdır: geri sayım duvar süresiyle ilerler, mola sırasında kullanım engellenmez.

## Doğrulama

Sonuçlar ve çalıştırma bağlantıları: [TASK-012](../tasks.md). macOS testleri benzetilmiş saatle çalışır ve Windows kabulü değildir. Windows CI uçtan uca testi sentetik runner'dadır; hafta içi / hafta sonu geçişi, gece yarısı, saat dilimi ve yaz saati Windows'ta **sınanmadı** (yalnız birim testleri). Lenovo: NOT RUN.
