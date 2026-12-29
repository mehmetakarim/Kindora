# ADR-0019 — Bulut hesabı, aile modeli ve cihaz anahtarıyla eşleştirme

- **Tarih:** 2026-12-28
- **Durum:** **Önerildi — P2.B'de uygulandı (dal `wp-p2b`)**. `main` birleştirmesi, barındırılan Supabase projesi ve kabul kullanıcı kararıdır.
- **Karar türü:** Teknik uygulama yöntemi
- **Yerine geçtiği:** [ADR-0008](0008-cihaz-kimligi-ve-eslestirme.md) (cihaz kimliği yöntemi: C1 yerine C2)
- **İlgili belgeler:** [ADR-0002](0002-supabase-sqlite-gorev-ayrimi.md), [ADR-0012](0012-mevcut-windows-hesabinda-calisma.md), [ADR-0013](0013-masaustu-kabugu-helper-koprusu.md), [ADR-0018](0018-yerel-ebeveyn-politika-yonetimi.md), [TASK-014](../tasks.md)

## Bağlam ve problem

Ebeveynin gerçek bir hesabı, ailesi ve cihaz listesi; çocuk bilgisayarının da ebeveynden ayrı, iptal edilebilir bir kimliği gerekiyor. Kısıtlar:

- Çocuk ve ebeveyn aynı Windows hesabını kullanabilir (ADR-0012): diskteki her belirteç çocuğun eline geçebilir.
- Uzun ömürlü `service_role` istemcide bulunamaz; ebeveyn oturumu cihaz kimliği yerine geçemez; cihazın söylediği bir kimlik numarası kanıt değildir.
- RLS tek başına cihaz kimlik doğrulaması sayılamaz.
- Yerel ölçüm, kurallar ve ADR-0018 kapısı değişmemelidir.

## Değerlendirilen seçenekler

1. **Cihaz başına Supabase Auth kullanıcısı** (ADR-0008 C1). Reddedildi: cihaz, kopyalanabilen bir yenileme belirteci saklardı; aileler arası ayrım claim'lerin doğruluğuna kalırdı.
2. **Cihaz anahtarı + kısa ömürlü belirteç.** Reddedildi (şimdilik): belirteç, çalınabilecek ikinci bir sır ekler; cihaz 5 dakikada bir tek istek yaptığı için kazancı yok.
3. **Seçilen: her istek cihaz anahtarıyla imzalanır.** Cihazda taşınabilir sır yoktur.

## Karar

### 1. Güven sınırları

| Taraf | Kanıtı | Yapabildiği |
|---|---|---|
| Ebeveyn paneli | Supabase Auth oturumu + **doğrulanmış e-posta** + aile üyeliği | Kendi ailesini okur; aile, çocuk, eşleştirme ve iptal işlemleri |
| Agent (LocalService) | Eşleştirmeye özgü P-256 anahtarıyla imza | Kendi eşleştirme isteği ve kendi eşitlemesi |
| Çocuk arayüzü | Yok | Eşleştirme durumunu görür, kod ister, bekleyen kodu iptal eder. Eşleştirmeyi **kaldıramaz** |
| Sunucu işlevleri | `service_role` yalnız Edge Function ortamında | İmza doğrulandıktan sonra `device_api_*` SQL işlevleri |

Oturum açmak üyelik değildir: her işlem üyeliği veritabanında yeniden denetler. Ebeveyn oturumu yerel kural yazma yetkisi **vermez**; `--dev-parent-policy` kapısı değişmedi.

### 2. Veri modeli

`profiles`, `families`, `family_members`, `children`, `devices`, `device_pairing_requests`, `device_credentials`, `device_policy_assignments`, `audit_events`; `private` şemasında nonce ve deneme sayaçları. Kaynak: [migration](../../supabase/migrations/20261228090000_family_and_device_pairing.sql).

- Bütün tablolarda RLS açık. Ebeveyn yalnız üyesi olduğu aileyi okur; doğrudan yazabildiği tek şey çocuk profili adıdır. Diğer yazmalar `SECURITY DEFINER` RPC'lerdir (`create_family`, `claim_pairing_code`, `approve_pairing`, `reject_pairing`, `revoke_device`).
- Aile tutarlılığı bileşik yabancı anahtarlarla da zorlanır: cihaz ile çocuğu farklı ailede olamaz.
- `device_credentials` ve `private.*` hiçbir istemciye görünmez. Cihaz başına tek etkin anahtar; kullanılmış anahtar yeniden kaydedilemez.
- `device_policy_assignments` yalnız veri modelidir: agent sürüm numarasını kaydeder, **uygulamaz**.

### 3. Eşleştirme

1. Çocuk ekranında "Kod oluştur" → agent yeni bir anahtar üretir ve açık anahtarı imzalı istekle gönderir.
2. Sunucu 8 karakterli (32 simge), 10 dakikalık, tek kullanımlık kod döndürür; yalnız özetini saklar. Ekranda kod, QR (`kindora://pair?v=1&code=…`) ve **denetim sayısı** görünür.
3. Ebeveyn kendi oturumuyla kodu girer → istek onun ailesine bağlanır, kod o anda tükenir.
4. Ebeveyn iki ekrandaki denetim sayısını karşılaştırır, çocuğu seçer ve **ayrıca onaylar**. Cihaz ancak burada oluşur.
5. Agent sonucu imzalı sorguyla öğrenir ve kalıcılaştırır.

Denetim sayısını cihaz kendi açık anahtarından hesaplar; sunucudan almaz. Başkasının kodunun girilmesini görünür kılar; 6 hane olduğu için kriptografik kanıt değil, insan denetimidir. Kod veya QR tek başına yetki vermez. Kod girişi kullanıcı başına 15 dakikada 10, kod isteme IP başına saatte 20 denemeyle sınırlıdır; geçersiz, süresi dolmuş ve kullanılmış kod aynı yanıtı alır.

### 4. İmzalı istek

`KINDORA-DEVICE-V1`, eylem, anahtar parmak izi, zaman, nonce ve gövde özeti imzalanır (ECDSA P-256). Sunucu ±5 dakika sapma kabul eder ve nonce'u bir kez kullandırır. Saat sapmışsa agent sunucu saatini **yalnız imzada** kullanır; yerel saat ve ölçüm değişmez. Biçimin iki uygulaması (`crates/device-cloud/src/protocol.rs`, `supabase/functions/device/verify.ts`) aynı sabit değerlerle ve gerçek agent'la sınanır.

### 5. Agent tarafı

- **Varsayılan kapalı.** Agent klasöründeki, yalnız yöneticinin yazabildiği `kindora-cloud.json` (`version`, `server_url`) yoksa bulut iş parçacığı ve ağ erişimi yoktur. HTTPS zorunludur; geri döngüde http yalnız `dev_allow_loopback_http` ile (DEV/CI).
- Kod istenmemiş, eşleştirilmemiş cihaz ağa çıkmaz.
- Durum ayrı `kindora-cloud.db` dosyasındadır; kullanım ve politika veritabanlarına dokunulmaz. Kod yalnız bellektedir.
- Eşitleme 5 dakikada bir; hatada 5 sn–15 dk geri çekilme. Kesinti veya anlaşılmayan yanıt eşleştirmeyi **kaldırmaz**; yalnız sunucunun açık `device_revoked` yanıtı kaldırır.
- Sunucu yanıtı güvenilmez girdidir: boyut, biçim ve alanlar denetlenir.
- IPC'ye `GET_PAIRING`, `START_PAIRING`, `CANCEL_PAIRING` eklendi. Hiçbiri kural veya kısıtlama değiştirmez.

### 6. İptal ve başka aileye geçiş

Cihaz ancak **mevcut ailenin ebeveyni** iptal edince boşa çıkar: agent bir sonraki eşitlemede öğrenir, anahtarı siler, "eşleştirilmemiş" olur. Yeni aile yeni kod, yeni anahtar ve yeni cihaz kaydıyla başlar; eski ailenin kayıtları taşınmaz. Eşleştirilmiş agent yeni eşleştirme başlatmaz. Yerel kurallar ve kullanım verisi hiçbir adımda silinmez.

### 7. Ebeveyn paneli

- Mevcut panelde üç sekme: Süre kuralları (P2.A, değişmedi), Ailem, Cihazlarım.
- Oturum **yalnız bellektedir**; uygulama kapanınca veya 15 dakika işlem yapılmayınca biter. Bedeli: her açılışta yeniden giriş.
- E-posta doğrulama ve parola sıfırlama bağlantıyla değil 6 haneli kodla yapılır. İletiler hesabın var olup olmadığını açıklamaz (sunucuda telefon doğrulamasının da açık olması gerekir; barındırılan projede aynı ayar yapılmalıdır).
- Yanıt gelmeyen işlem "Doğrulanamadı" gösterilir; başarı veya başarısızlık denmez.
- Örnek veri yalnız tarayıcı demosundadır ve her ekranda işaretlidir. Ayarsız Tauri derlemesi örnek veri göstermez. Gizli anahtarla derlenen panel çalışmayı reddeder.

### 8. Bilinen sınırlar

- **Yönetici veya LocalService olarak çalışan kod** cihaz anahtarını dışarı alamasa da *kullanabilir* ve ayar dosyasını değiştirebilir (ADR-0012).
- **İlk eşleştirme:** çocuk kendi açtığı hesapla cihazı önce kendi "ailesine" bağlayabilir. Bugünkü tasarımda önlenemez (**açık üretim engeli**, aşağıda); çocuk ekranı aile adını gösterir, ebeveyn kendi panelinde cihazı göremez.
- Anahtar, TPM yoksa yazılım sağlayıcısındadır. Kullanılan sağlayıcı anahtar adına yazılır ve yalnız ona sorulur.
- Çevrimdışı cihaz iptali öğrenemez; bu süre içinde sunucuda işlem yapamaz ama yerelde "eşleştirilmiş" görünür.
- IP başına sınır, barındırılan ortamın ilettiği başlığa dayanır; orada doğrulanmadı.
- Aile daveti (ikinci ebeveyn), aile / hesap silme ve çocuk profili silme arayüzü yoktur.

## Doğrulama

Sonuçlar ve NOT RUN listesi [TASK-014](../tasks.md) içindedir. Veritabanı, Auth ve agent uyumu CI'da **gerçek yerel Supabase** ile (`cloud-p2b`), Windows tarafı gerçek LocalService agent'ı ve CNG anahtarıyla (`windows-p2b`) sınanır.

## Açık üretim engeli — cihazın yanlış aile tarafından sahiplenilmesi

**Durum: AÇIK** (2026-12-28, kullanıcı kararıyla engel olarak kaydedildi). Bu engel kapanmadan bulut eşleştirme üretimde açılmaz.

> **P2.C (2026-12-28):** standart Windows hesabı için teknik çözüm [ADR-0020](0020-cihaz-sahipligi-ve-kurtarma.md) ile uygulandı; yönetici hesabında eşleştirme güvenli biçimde reddedilir. §3'teki akışa cihazda onay adımı eklendi. Engelin kapatılması ADR-0020'nin kabulüne ve oradaki açık kararlara bağlıdır.
>
> **2026-12-29:** ADR-0020 kabul edildi; standart hesap için kapanma koşulu karşılandı. Yönetici hesapta bulut eşleştirme kapalıdır ve kurcalama riski açık kalır. Aşağıdaki maddeler P2.B tarihindeki durumdur. Bulut, diğer üretim engelleri nedeniyle varsayılan kapalı kalır.

- **Risk:** ilk eşleştirmede cihazı, kodu ilk kullanan ve onaylayan hesap sahiplenir. Kodu çocuk ekranı gösterdiği için çocuk (veya koda erişen başka biri) cihazı kendi açtığı bir hesaba bağlayabilir. Sunucu bunu gerçek ebeveynden ayıramaz; denetim sayısı yalnız iki ekranın aynı cihaza ait olduğunu gösterir, kişinin yetkisini değil.
- **Bugünkü azaltma (yeterli değil):** çocuk ekranı bağlı aile adını gösterir; bulut varsayılan kapalıdır; sunucudan gelen politika uygulanmaz.
- **Kapanma koşulu:** ilk sahiplenmeyi cihazda ebeveyn / yönetici yetkisine bağlayan ve yanlış sahiplenmeden kurtarma yolunu tanımlayan, onaylanmış bir karar (ayrı ADR) ve onun testleri. Yöntem henüz seçilmedi. Çocuğun hesabı yöneticiyse kalan risk ayrıca yazılır ([ADR-0012](0012-mevcut-windows-hesabinda-calisma.md)).

## Üretime açmadan önce (her biri ayrı onay)

Barındırılan proje ve bölge, migration'ın uygulanması, SMTP, Edge Function dağıtımı, IP başlığı doğrulaması, saklama süresi ve hesap silme (KVKK / GDPR), kurucunun `kindora-cloud.json` yazması.
