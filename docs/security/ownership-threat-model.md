# Tehdit modeli — cihaz sahipliği ve kurtarma

- **Tarih:** 2026-12-28 (P2.C)
- **Kapsam:** cihazın bir aileye ilk bağlanması, yanlış bağlanma ve bağın geri alınması. Eşleştirme imzası ve aile yalıtımı: [ADR-0019](../decisions/0019-bulut-hesabi-aile-ve-cihaz-eslestirme.md). Seçilen önlemler: [ADR-0020](../decisions/0020-cihaz-sahipligi-ve-kurtarma.md).
- **Karar kaydı (2026-12-29):** T5 ve T10 için ürün kararı verildi ([ADR-0020](../decisions/0020-cihaz-sahipligi-ve-kurtarma.md) "Kapanan kararlar"). Kararlar bu riskleri **kapatmaz**; ikisi de açık kalır.
- **Bakım:** sahiplik, IPC yetkisi veya hesap türü değişince güncellenir.

## Korunan şey

Bir cihazın hangi aileye ait olduğu. Yanlış aile sahiplenirse gerçek ebeveyn cihazı göremez; ileride sunucudan kural dağıtılırsa kuralları da yanlış kişi yazar. Yerel kullanım verisi ve yerel kurallar ayrı varlıktır: sahiplik değişse de korunmalıdır.

## Kim, neyi yapabilir?

| Aktör | Yapabildiği kabul edilen |
|---|---|
| Çocuk, **standart** Windows hesabı | Kodu görür, IPC'de izinli komutları çağırır, kendi e-postasıyla hesap açar, kodu o hesapta kullanır, cihazın başındadır |
| Çocuk, **yönetici** Windows hesabı | Yukarıdakiler + agent klasörüne yazar, servisi değiştirir, yeni standart hesap açar, `kindora-cloud.db`'yi siler |
| Kodu veya QR'ı gören üçüncü kişi | Kodu kendi hesabında kullanır; cihaza erişemez |
| Başka bir ailenin ebeveyni | Geçerli oturumu vardır; API'yi doğrudan çağırır |
| Cihazı eline geçiren kişi (ikinci el, çalıntı) | Fiziksel erişim; Windows'u yeniden kurabilir |
| Yanlış sahip | Cihazın kaydını yönetir, kurtarma anahtarını elinde tutar, başvuruya itiraz eder |
| Ağdaki saldırgan | İstekleri görür, geciktirir, yineler |

## Tehditler ve önlemler

| # | Tehdit | Önlem | Kalan risk |
|---|---|---|---|
| T1 | Çocuk kodu kendi hesabında kullanır | Cihaz, o hesaba gösterilen **onay anahtarı** cihazda yönetici izniyle girilmeden oluşmaz | Yok (standart hesap; yönetici parolasını bilmiyorsa) |
| T2 | Çocuk süreci onayı taklit eder | Onayın IPC komutu yoktur; yalnız yöneticinin yazabildiği dosya okunur, izinleri her okumada denetlenir | T5 |
| T3 | Koda / QR'a uzaktan erişen kişi | T1 ile aynı; cihaz ekranı bağlanılacak hesabı maskeli gösterir | Ebeveyn yanlış hesabı fark etmeden onaylarsa |
| T4 | Yönetici izni ebeveynlik sayılır | Dosya tek başına yetmez: anahtarı sunucu denetler, anahtar yalnız doğrulanmış hesaba verilir | — |
| T5 | **Çocuğun günlük hesabı yöneticidir** | Agent hesap türünü işletim sistemine sorar; yönetici veya belirsizse kod istemez. Sunucu da `standard` dışını reddeder. Uyarıyla geçiş yoktur (Karar 1) | **Açık.** Yönetici çocuk agent'ı değiştirebilir ya da yeni bir standart hesap açıp oradan sahiplenebilir. Hesap türü agent'ın beyanıdır; uzaktan kanıtlanmaz |
| T6 | Onay veya kod yeniden kullanılır | Tek kullanım, istek ve amaca bağlı özet, nonce, süre, 5 yanlışta kapanma | — |
| T7 | İptal edilmiş anahtar | Anahtar bir daha kaydedilemez, eşitleyemez, kurtarma açamaz | — |
| T8 | "Cihaz bende" diyerek devralma | Başvuru sahipliği değiştirmez; kanıt, kurtarma anahtarı veya mevcut sahibin kaldırmasıdır | — |
| T9 | Kurtarma yoluyla veri sızması | Bağ yalnız kapanır; cihaz, çocuk ve kural kaydı eski ailede kalır. Başvuran aile bilgisini, sahip başvuranı görmez | Cihaz ekranındaki maskeli adres (ilk harf + alan adı) |
| T10 | Yanlış sahip kurtarmayı engeller | İtiraz başvuruyu kapatmaz, kaydedilir | **Açık.** Kurtarma anahtarı yanlış sahiptedir ve destek incelemesi varsayılan kapalıdır; yetkili ve prosedür sonra kararlaştırılacak (Karar 2) |
| T11 | Meşru ebeveyn hesabını kaybeder | Kurtarma anahtarı ile yeni hesaptan bağ kapatılır; parola sıfırlama e-postayla | Hem e-posta hem anahtar kaybolursa T10 ile aynı |
| T12 | Kesinti veya sahte yanıt bağı koparır | Yalnız sunucunun açık `device_revoked` yanıtı koparır; yerel veri hiçbir durumda silinmez | — |
| T13 | Windows'u yeniden kurarak kaçma | Yeni anahtar = yeni cihaz; eski kayıt ve veri aktarılmaz | Kindora cihazdan silinebilir (ADR-0012) |

## Kanıtlanmayanlar

- Hesap sahibinin **yetişkin** veya çocuğun velisi olduğu. Doğrulanan yalnız e-posta erişimidir.
- Yönetici hesabında onayı veren kişinin ebeveyn olduğu (T5). Bu yüzden orada eşleştirme **kapalıdır**.
- Cihazın bütünlüğü: standart hesap denetimi agent'ın beyanıdır, uzaktan güvenilir bütünlük kanıtı (attestation) değildir.
- Kindora'nın yönetici yetkili bir kullanıcıya karşı kurcalamaya dayanıklı olduğu.
