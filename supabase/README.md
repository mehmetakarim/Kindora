# Kindora — Supabase

Aile modeli, RLS ve cihaz eşleştirme ucu. Karar: [ADR-0019](../docs/decisions/0019-bulut-hesabi-aile-ve-cihaz-eslestirme.md); sahiplik ve kurtarma: [ADR-0020](../docs/decisions/0020-cihaz-sahipligi-ve-kurtarma.md).

`private.recovery_operators` boştur ve boş kalmalıdır: destek süreci tanımlanmadan elle kurtarma kararı verilmez.

Buradaki komutlar yalnız **yerel** yığını (Docker) kullanır. Barındırılan projeye bağlanmaz; migration ve dağıtım ayrıca kullanıcı onayı ister. İlk açılış birkaç GB imaj indirir: önce boş disk alanını kontrol edin.

| Komut | Sınadığı |
|---|---|
| `npm run start` / `stop` / `reset` | Yerel yığın; migration boş veritabanına uygulanır |
| `npm run lint`, `npm run test:db` | Şema denetimi; pgTAP ile RLS yalıtımı ve eşleştirme yaşam döngüsü |
| `npm run test:e2e` | Auth, API üzerinden yalıtım, imza ve saldırı senaryoları |
| `npm run test:desktop` | Ebeveyn panelinin gerçek veri katmanı (`apps/desktop` bağımlılıkları kurulu olmalı) |
| `npm run test:agent` | Gerçek agent ve helper (önce `cargo build -p windows-agent -p windows-session`) |

Panel derlemesi `VITE_SUPABASE_URL` ve `VITE_SUPABASE_PUBLISHABLE_KEY` ister (yayımlanabilir anahtar; gizli anahtar reddedilir).
