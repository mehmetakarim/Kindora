# brain.md — Kindora güncel session durumu

> Kısa devralma notu. Konuşma dökümü değildir. Kurallar: [AGENTS.md](AGENTS.md).

## Son güncelleme

- **Tarih:** 2026-12-29 (+03, Europe/Istanbul)
- **Güncelleyen:** Claude Code — P2.C güvenli cihaz sahipliği ve kurtarma, `main` birleştirmesi

## Git durumu (son kontrol)

- **Branch:** `main`; `wp-p2c` fast-forward ile birleştirildi (`66bd340` → `7635b69`). `main`'de P1.A–P1.F, P1.E.7, P2.A, P2.B ve P2.C var.
- **Prerelease'ler:** `p1a-windows-test.2` (`a031ab7`), `p1b-windows-test.1` (`2fb82cf`), `p1c-windows-test.1` (`584f4d1`), `p1d-windows-test.1` (`293e06a`).
- Güncel HEAD için `git log -1`.
- **Kimlik (depo-yerel):** `Mehmet Akar <11380904+mehmetakarim@users.noreply.github.com>`; AI attribution kapalı.

## Aktif hedef

**TASK-015 (P2.C): güvenli cihaz sahipliği ve kurtarma** kodlandı ve test edildi (`8e586f3`: `cloud-p2b`, `windows-p2b` ve 21 regresyon PASS). [ADR-0020](docs/decisions/0020-cihaz-sahipligi-ve-kurtarma.md), [tehdit modeli](docs/security/ownership-threat-model.md), sonuçlar: [TASK-015](docs/tasks.md). Bulut eşleştirme üretimde kapalı kalır.

- **Sahiplik = üç kanıt:** doğrulanmış hesap + o hesaba gösterilen onay anahtarı + anahtarın cihazda yönetici dosyasıyla (`kindora-ownership-approval.json`) girilmesi. Günlük Windows hesabı yönetici / belirsizse ret.
- **Kurtarma devretmez,** yalnız eski bağı kapatır: sahip kaldırır veya 20 karakterlik kurtarma anahtarı. Yetkili incelemesi kapalı (liste boş).
- **Sunucu:** `supabase/` — migration + RLS, `functions/device` (cihaz imzasını doğrular), RPC'ler. Yalnız **yerel yığında** (CI) çalıştırıldı; barındırılan proje yok, bağlanılmadı.
- **Agent:** `crates/device-cloud` + `crates/windows-agent/src/cloud*`. Varsayılan kapalı (`kindora-cloud.json` yoksa ağ yok). Kimlik = CNG anahtarının her istekteki imzası; ayrı `kindora-cloud.db`. Sunucudan gelen politika yalnız sürüm olarak kaydedilir, **uygulanmaz**.
- **Masaüstü:** çocukta "Cihaz eşleştirme" sekmesi (kod, QR, denetim sayısı); ebeveynde Ailem / Cihazlarım. Oturum yalnız bellekte. Derleme ayarı: `VITE_SUPABASE_URL`, `VITE_SUPABASE_PUBLISHABLE_KEY`.
- **Değişmedi:** politika motoru, kullanım verisi, `--dev-parent-policy` kapısı (varsayılan kapalı). Ebeveyn oturumu yerel kural yazma yetkisi vermez.
- **Yerel Docker:** imaj indirmek dahili diski doldurdu ([NOTE-017](docs/solutions.md)); bulut testleri CI'da çalışır.

## Tamamlanan aşamalar (geliştirme/test; üretim yayını değildir)

- **TASK-014 (P2.B)** `main` `14243b1`: bulut hesabı, aile, cihaz eşleştirme ([ADR-0019](docs/decisions/0019-bulut-hesabi-aile-ve-cihaz-eslestirme.md)).
- **TASK-013 (P2.A)** `main` `58fd578`: yerel ebeveyn paneli; yazma yalnız DEV kapısıyla, üretimde salt okunur ([ADR-0018](docs/decisions/0018-yerel-ebeveyn-politika-yonetimi.md)).
- **TASK-012 (P1.F)** `main` `77f95fd`: haftalık çizelge ve politika sonucu; `DISPLAY_ONLY`, kısıtlama motoruna bağlı değil ([ADR-0017](docs/decisions/0017-yerel-sure-politikasi-motoru.md)).
- **TASK-010 (P1.E)** — kısıtlama PoC'u, hepsi **varsayılan kapalı** DEV/CI; E.0–E.6B.2 ve E.7 `main`'de ([ADR-0016](docs/decisions/0016-yerel-kindora-kisitlamasi-poc.md), [plan](docs/plans/p1e-proposal.md)).
  - E.6B.1 ve E.6B.2 nihai PASS **değildir**: Lenovo'da operatör bildirimi var, açık senaryolar NOT RUN ([kabul planı](docs/plans/p1e6b1-lenovo-kabul.md)). Paket `Kindora-P1E6B2-Windows-x64`: TASK-010.
  - E.6B.3 (`TOPMOST`) ve E.8+ başlamadı; kapılar ADR-0016 §19.11, §23.7, §24.9.
- **TASK-009 (P1.D):** Lenovo Acceptance PASS (D-11/D-12 NOT RUN). **TASK-008 (P1.C):** Lenovo temel kabul PASS (C-11 NOT RUN).

## Gerçek durum (kısa)

- **Helper rolleri:** `kindora-helper activity` arka plan raporlayıcısı (Zamanlanmış Görev, yöneticisiz); `bridge` masaüstü alt süreci, yedek raporlayıcı ([ADR-0015](docs/decisions/0015-bagimsiz-session-helper-ve-oturum-acilisi.md)).
- **Agent:** LocalService; tek raporlayıcı kiralaması; ölçüm `kindora.db`, yönetilen politika `kindora-policy.db`, eşleştirme `kindora-cloud.db`.
- **IPC:** 12 komut. Kural veya kısıtlama değiştiren, sahipliği onaylayan komut **yok**; eşleştirme / kurtarma komutları yalnız kod ister / iptal eder.
- **Kapsam dışı:** kilit, engelleme, program kapatma, uzaktan kontrol, Flutter.
- **Ortam:** macOS 27 arm64, Rust 1.94 (workspace 1.89), Node 24 (`~/.nvm`), Deno 2.7. Windows: GitHub `windows-2022`; yerel Supabase: GitHub `ubuntu-24.04`.

## Çalıştırılmamış testler (hepsi NOT RUN; ayrıntı ilgili görevde)

- **P2.B / P2.C:** barındırılan Supabase (Auth, SMTP, Edge Function, vekil IP başlığı), TPM'li gerçek donanım, yeni ekranların Windows'taki görünümü, panelin onay düğmesiyle Windows'ta uçtan uca akış, Lenovo.
- **P2.A / P1.F / E.7:** panelin Kaydet düğmesiyle Windows'ta uçtan uca kayıt; kart ve panelin Windows görünümü; Windows'ta gece yarısı / saat dilimi / yaz saati.
- **E.6B.1 / E.6B.2:** birlikte donma, gerçek oturum kapatma, M-09…M-13, tak-çıkar, %150.
- **Genel:** Windows Home, standart kullanıcı hesabı, uyku / kullanıcı değiştirme.

## Açık kararlar ve riskler

- **Yönetici hesap:** servis, görev, dosyalar ve cihaz anahtarının kullanımı korunamaz; tespit edilir, engellenmez (ADR-0012, ADR-0019 §8).
- **Karar (2026-12-29) — yönetici hesap:** yerel Kindora her hesapta çalışır; bulut eşleştirme standart hesap ister, uyarıyla geçiş yok. Bu denetim cihaz bütünlüğü kanıtı değildir; kurcalama riski **açık** (ADR-0020).
- **Karar (2026-12-29) — kurtarma:** sahibin iptali ve kurtarma anahtarı açık; destek incelemesi varsayılan kapalı, personel / prosedür **sonra kararlaştırılacak**. O zamana kadar sahip iş birliği yapmaz ve anahtar yoksa cihaz geri alınamaz (açık risk).
- **Üretim öncesi kararlar:** barındırılan proje ve bölge, SMTP, saklama / hesap silme (KVKK) — ADR-0019 son bölüm.
- **ADR durumları:** 0017, 0018, 0019, 0006, 0007, 0009, 0010, 0011 Önerildi; 0020 Kabul edildi; 0008 yerine 0019.
- **`main` CI:** `7061f69` ilk denemede 23 / 23 PASS. **OBS-017** (`windows-p1e6a` pencere takılması, `de1edf5`) yinelenmedi; kök neden belirlenmedi, açık risk.
- **OBS-016:** tarihsel olayın kök nedeni **kanıtlanmadı** (ADR-0016 §22.5). **OBS-015:** `expired` / `hard_deadline` etiketi ara sıra değişir; semantik önerisi uygulanmadı.
- **E.5A / E.6B açık riskleri:** kurulum klasörü sahipliği, `request_id` işaretinin kalıcı yükselmesi, gözetmen ile ekran sürecinin birlikte donması — TASK-010 ve ADR-0016 §16, §21.
- **Teslim:** kurucu ve imzalama yok. R-14 (Bootstrap 6 alfa).

## Sonraki somut adım (öneri — otomatik başlatma yetkisi değildir)

1. Kullanıcının belirttiği sonraki görev: **güvenli uzaktan politika senkronizasyonu** (ayrı ADR, ADR-0018 §1). Başlatılmadı; kullanıcının görev tanımı beklenir.
2. Barındırılan Supabase geliştirme projesi: kullanıcı oluşturur / onaylar; ardından migration, SMTP ve Edge Function dağıtımı, gerçek bağlantı doğrulaması.
3. Eski uzak `wp-*` / `p1e1-obs011` dalları duruyor; silinmesi kullanıcı kararı.

## İlgili belgeler

[AGENTS.md](AGENTS.md) · [docs/architecture.md](docs/architecture.md) · [docs/tasks.md](docs/tasks.md) · [docs/decisions/](docs/decisions/README.md) · [docs/solutions.md](docs/solutions.md) · [supabase/README.md](supabase/README.md)
