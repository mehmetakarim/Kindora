# ADR-0020 — Güvenli cihaz sahipliği ve sahiplik kurtarma

- **Tarih:** 2026-12-28
- **Durum:** **Kabul edildi** (kullanıcı kararı, 2026-12-29); P2.C'de uygulandı ve `main`'e birleştirildi. 2026-12-28'de iki açık kararla önerilmişti; ikisi de aşağıda kapandı.
- **Karar türü:** Güvenlik kararı ve teknik uygulama yöntemi
- **Tamamladığı:** [ADR-0019](0019-bulut-hesabi-aile-ve-cihaz-eslestirme.md) "Açık üretim engeli". ADR-0019'un anahtar, imza ve RLS kararları değişmedi.
- **İlgili belgeler:** [Tehdit modeli](../security/ownership-threat-model.md), [ADR-0012](0012-mevcut-windows-hesabinda-calisma.md), [ADR-0018](0018-yerel-ebeveyn-politika-yonetimi.md), [TASK-015](../tasks.md)

## Bağlam ve problem

P2.B'de cihazı, çocuk ekranındaki kodu ilk kullanan hesap sahipleniyordu; bu çocuğun kendi hesabı olabilir. Yanlış sahiplenen aile kaldırmadıkça cihazı geri almanın yolu da yoktu.

## Değerlendirilen seçenekler

1. **Yalnız yönetici izni (UAC).** Reddedildi: yönetici olmak ebeveyn olmak değildir ve kimin hesabına bağlanıldığını göstermez.
2. **Yalnız ebeveyn hesabı + denetim sayısı** (P2.B). Reddedildi: çocuk da hesap açabilir.
3. **Ebeveynin masaüstünde oturum açıp cihazı sahiplenmesi.** Reddedildi: ebeveyn parolası çocuğun bilgisayarına yazılır.
4. **Seçilen: üç kanıt birlikte** — hesap, o hesaba verilen onay anahtarı, anahtarın cihazda yönetici izniyle girilmesi.

## Karar

### 1. İlk sahiplenme

1. Çocuk ekranı kod ister. Agent, isteyen sürecin Windows hesap türünü **işletim sisteminden** okur (pipe istemcisinin belirteci). Yönetici veya okunamayan hesapta kod istenmez, ağa çıkılmaz.
2. Doğrulanmış ebeveyn kodu kendi ailesinde kullanır. Sunucu yalnız bu yanıtta 16 karakterlik **onay anahtarını** gösterir ve özetini saklar.
3. Cihaz, bağlanılacak hesabı maskeli gösterir (`a***e@example.test`) ve yanlış hesap için uyarır.
4. Ebeveyn, çocuğun bilgisayarında paneli yönetici olarak açıp anahtarı girer. Panel `kindora-ownership-approval.json` dosyasını agent klasörüne yazar; agent izinleri denetler ve anahtarı cihaz imzasıyla gönderir.
5. Kodu kullanan hesap çocuğu seçip onaylar. Cihaz ancak burada oluşur; sunucu cihaz onayı yoksa reddeder.

Kod, QR, hesap, yönetici izni veya onay dosyası **tek başına** sahiplik vermez. Onayın IPC komutu yoktur. Beş yanlış anahtar isteği kapatır.

### 2. Güvenli ret

Güvenilir ebeveyn onayı sağlanamayan yerde eşleştirme yapılmaz: günlük Windows hesabı yönetici ya da belirsizse agent, `standard` dışındaki türde sunucu reddeder. Yerel Kindora etkilenmez. `dev` türü yalnız geliştirme platformu içindir.

**Politika kapısı:** sahipliği doğrulanmamış veya bağı kapanmış cihaza sunucuda politika atanamaz (veritabanı tetikleyicisi). Agent sunucudan gelen politikayı zaten uygulamaz.

### 3. Kurtarma

Kurtarma cihazı kimseye **devretmez**; yalnız eski bağı kapatır. Yeni aile §1'deki bütün adımlarla ve yeni anahtarla başlar.

| Yol | Kanıt | Durum |
|---|---|---|
| Mevcut sahip kaldırır | Aile üyeliği | Açık |
| Kurtarma anahtarı | Eşleştirme bitince sahibine bir kez gösterilen, yenilenebilen 20 karakter | Açık |
| Yetkili inceleme | Başvuru + kimlik kanıtı + 72 saat itiraz süresi + kayıt numarası | **Varsayılan kapalı** (Karar 2): yetkili listesi boştur, istemciden doldurulamaz |

Başvuru, eşleşmiş cihazdan kod istenerek açılır; hesap kodu kullanır ve cihazda aynı dosya yöntemiyle onaylanır. Bunlar sahiplik kanıtı değil, başvuru koşuludur. Reddedilen, geri çekilen veya süresi dolan başvuru hiçbir şeyi değiştirmez. Mevcut sahip başvuruyu görür ve itiraz edebilir; itiraz kaydedilir, başvuruyu kapatmaz.

Bağ kapanınca eski anahtar iptal edilir; cihaz, çocuk ve kural kayıtları eski ailede kalır. Agent kapanmayı imzalı eşitlemeyle öğrenir, anahtarını siler; yerel kullanım verisi ve süre kuralları korunur. Bütün adımlar `private.recovery_log`'a, ailenin görmesi gerekenler `audit_events`'e yazılır (başvuranın kimliği olmadan).

### 4. Varsayılanlar

Bulut ve `--dev-parent-policy` varsayılan kapalı kalır. Barındırılan projeye dağıtım yapılmadı.

## Kapanan kararlar (kullanıcı, 2026-12-29)

**Karar 1 — Yönetici hesaplar.** Soru: ADR-0012 ayrı çocuk hesabını zorunlu tutmaz; eşleştirme standart hesap istesin mi?

- Yerel Kindora desteklenen bütün Windows hesaplarında çalışır; ADR-0012 yerel kullanım için geçerlidir.
- Bulut eşleştirme için günlük Windows hesabı **standart olmak zorundadır**. Yönetici veya belirlenemeyen hesapta reddedilir.
- Reddedilen seçenek: uyarıyla izin vermek. Böyle bir geçiş açılmaz.
- Standart hesap denetimi, uzaktan güvenilir **cihaz bütünlüğü kanıtı değildir** ve öyle sunulmaz.
- Yönetici yetkili kullanıcının kurcalama riski (T5) **açık kalır**.

**Karar 2 — Sahiplik kurtarma.** Soru: kurtarma başvurusuna kim, hangi kanıtla karar verir?

- Mevcut sahibin iptali ve kurtarma anahtarıyla eski bağın kapatılması açıktır.
- Yetkili destek incelemesi **varsayılan kapalı** kalır. Personel, rol, kimlik kanıtları ve inceleme prosedürü **sonra kararlaştırılacaktır**; o karar olmadan açılmaz.
- Otomatik sahiplik devri yoktur. Eski anahtarın iptali, yeni anahtar ve yerel verinin korunması kuralları değişmez.
- Kabul edilen sonuç (T10, **açık risk**): sahip iş birliği yapmaz ve kurtarma anahtarı yoksa cihaz geri alınamaz.

## Bilinen sınırlar

- Hesap türü agent'ın beyanıdır; agent'ı değiştirebilen yönetici bunu yanıltabilir. Uzaktan doğrulama (attestation) yoktur.
- Yetişkinlik veya velayet kanıtlanmaz; doğrulanan e-posta erişimidir.
- P2.B'de oluşturulmuş cihaz kayıtlarının sahipliği doğrulanmamış sayılır (barındırılan proje olmadığı için gerçek kayıt yoktur).
- Onay dosyası agent klasöründe okunabilir kalır. Anahtar tek kullanımlıktır ve yalnız yöneticinin yazabildiği dosyadan, cihaz imzasıyla kabul edilir; okumak yetki vermez.
- Yönetici `kindora-cloud.db`'yi silerse cihaz yeni kimlikle başlar; eski kayıt eski ailede "bağlı değil" kalır, veri taşınmaz.

## Doğrulama

Sonuçlar ve NOT RUN listesi [TASK-015](../tasks.md) içindedir.
