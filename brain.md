# brain.md — Kindora güncel session durumu

> Kısa devralma notu. Konuşma dökümü değildir. Kurallar: [AGENTS.md](AGENTS.md).

## Son güncelleme

- **Tarih:** 2026-12-28 (+03, Europe/Istanbul)
- **Güncelleyen:** Claude Code — P2.B bulut hesabı, aile yönetimi ve cihaz eşleştirme, `main` birleştirmesi

## Git durumu (son kontrol)

- **Branch:** `main`; `wp-p2b` fast-forward ile birleştirildi (`f0534b3` → `14243b1`). `main`'de P1.A–P1.F, P1.E.7, P2.A ve P2.B var.
- **Prerelease'ler:** `p1a-windows-test.2` (`a031ab7`), `p1b-windows-test.1` (`2fb82cf`), `p1c-windows-test.1` (`584f4d1`), `p1d-windows-test.1` (`293e06a`).
- Güncel HEAD için `git log -1`.
- **Kimlik (depo-yerel):** `Mehmet Akar <11380904+mehmetakarim@users.noreply.github.com>`; AI attribution kapalı.

## Aktif hedef

**TASK-014 (P2.B): bulut hesabı ve cihaz eşleştirme kodlandı ve test edildi (`90713c3`: `cloud-p2b`, `windows-p2b` ve 21 regresyon PASS); `main`'de. **Açık üretim engeli var.**** Karar: [ADR-0019](docs/decisions/0019-bulut-hesabi-aile-ve-cihaz-eslestirme.md); sonuçlar ve NOT RUN: [TASK-014](docs/tasks.md).

- **Sunucu:** `supabase/` — migration + RLS, `functions/device` (cihaz imzasını doğrular), RPC'ler. Yalnız **yerel yığında** (CI) çalıştırıldı; barındırılan proje yok, bağlanılmadı.
- **Agent:** `crates/device-cloud` + `crates/windows-agent/src/cloud*`. Varsayılan kapalı (`kindora-cloud.json` yoksa ağ yok). Kimlik = CNG anahtarının her istekteki imzası; ayrı `kindora-cloud.db`. Sunucudan gelen politika yalnız sürüm olarak kaydedilir, **uygulanmaz**.
- **Masaüstü:** çocukta "Cihaz eşleştirme" sekmesi (kod, QR, denetim sayısı); ebeveynde Ailem / Cihazlarım. Oturum yalnız bellekte. Derleme ayarı: `VITE_SUPABASE_URL`, `VITE_SUPABASE_PUBLISHABLE_KEY`.
- **Değişmedi:** politika motoru, kullanım verisi, `--dev-parent-policy` kapısı (varsayılan kapalı). Ebeveyn oturumu yerel kural yazma yetkisi vermez.
- **Yerel Docker:** imaj indirmek dahili diski doldurdu ([NOTE-017](docs/solutions.md)); bulut testleri CI'da çalışır.

## Tamamlanan aşamalar (geliştirme/test; üretim yayını değildir)

- **TASK-013 (P2.A)** `main` `58fd578`: yerel ebeveyn paneli; yazma yalnız DEV kapısıyla, üretimde salt okunur ([ADR-0018](docs/decisions/0018-yerel-ebeveyn-politika-yonetimi.md)).
- **TASK-012 (P1.F)** `main` `77f95fd`: haftalık çizelge ve politika sonucu; `DISPLAY_ONLY`, kısıtlama motoruna bağlı değil ([ADR-0017](docs/decisions/0017-yerel-sure-politikasi-motoru.md)).
- **TASK-010 (P1.E)** — kısıtlama PoC'u, hepsi **varsayılan kapalı** DEV/CI; E.0–E.6B.2 ve E.7 `main`'de ([ADR-0016](docs/decisions/0016-yerel-kindora-kisitlamasi-poc.md), [plan](docs/plans/p1e-proposal.md)).
  - E.6B.1 ve E.6B.2 nihai PASS **değildir**: Lenovo'da operatör bildirimi var, açık senaryolar NOT RUN ([kabul planı](docs/plans/p1e6b1-lenovo-kabul.md)). Paket `Kindora-P1E6B2-Windows-x64`: TASK-010.
  - E.6B.3 (`TOPMOST`) ve E.8+ başlamadı; kapılar ADR-0016 §19.11, §23.7, §24.9.
- **TASK-009 (P1.D):** Lenovo Acceptance PASS (D-11/D-12 NOT RUN). **TASK-008 (P1.C):** Lenovo temel kabul PASS (C-11 NOT RUN).

## Gerçek durum (kısa)

- **Helper rolleri:** `kindora-helper activity` arka plan raporlayıcısı (Zamanlanmış Görev, yöneticisiz); `bridge` masaüstü alt süreci, yedek raporlayıcı ([ADR-0015](docs/decisions/0015-bagimsiz-session-helper-ve-oturum-acilisi.md)).
- **Agent:** LocalService; tek raporlayıcı kiralaması; ölçüm `kindora.db`, yönetilen politika `kindora-policy.db`, eşleştirme `kindora-cloud.db`.
- **IPC:** 11 komut. Kural veya kısıtlama değiştiren komut **yok**; eşleştirme komutları yalnız kod ister / iptal eder.
- **Kapsam dışı:** kilit, engelleme, program kapatma, uzaktan kontrol, Flutter.
- **Ortam:** macOS 27 arm64, Rust 1.94 (workspace 1.89), Node 24 (`~/.nvm`), Deno 2.7. Windows: GitHub `windows-2022`; yerel Supabase: GitHub `ubuntu-24.04`.

## Çalıştırılmamış testler (hepsi NOT RUN; ayrıntı ilgili görevde)

- **P2.B:** barındırılan Supabase (Auth, SMTP, Edge Function, vekil IP başlığı), TPM'li gerçek donanım, yeni ekranların Windows'taki görünümü, Lenovo.
- **P2.A / P1.F / E.7:** panelin Kaydet düğmesiyle Windows'ta uçtan uca kayıt; kart ve panelin Windows görünümü; Windows'ta gece yarısı / saat dilimi / yaz saati.
- **E.6B.1 / E.6B.2:** birlikte donma, gerçek oturum kapatma, M-09…M-13, tak-çıkar, %150.
- **Genel:** Windows Home, standart kullanıcı hesabı, uyku / kullanıcı değiştirme.

## Açık kararlar ve riskler

- **Yönetici hesap:** servis, görev, dosyalar ve cihaz anahtarının kullanımı korunamaz; tespit edilir, engellenmez (ADR-0012, ADR-0019 §8).
- **ÜRETİM ENGELİ (açık):** ilk eşleştirmede cihazı yanlış aile (ör. çocuğun kendi hesabı) sahiplenebilir. Kapanmadan bulut eşleştirme üretimde açılmaz (ADR-0019 "Açık üretim engeli").
- **Üretim öncesi kararlar:** barındırılan proje ve bölge, SMTP, saklama / hesap silme (KVKK) — ADR-0019 son bölüm.
- **ADR durumları:** 0017, 0018, 0019, 0006, 0007, 0009, 0010, 0011 Önerildi; 0008 yerine 0019.
- **`main` CI (`de1edf5`):** 21 / 23 ilk denemede, 2'si yeniden denemede PASS; `windows-p1e6a` pencere takılması OBS-017 (kök neden belirlenmedi).
- **OBS-016:** tarihsel olayın kök nedeni **kanıtlanmadı** (ADR-0016 §22.5). **OBS-015:** `expired` / `hard_deadline` etiketi ara sıra değişir; semantik önerisi uygulanmadı.
- **E.5A / E.6B açık riskleri:** kurulum klasörü sahipliği, `request_id` işaretinin kalıcı yükselmesi, gözetmen ile ekran sürecinin birlikte donması — TASK-010 ve ADR-0016 §16, §21.
- **Teslim:** kurucu ve imzalama yok. R-14 (Bootstrap 6 alfa).

## Sonraki somut adım (öneri — otomatik başlatma yetkisi değildir)

1. Üretim engeli: ilk sahiplenmeyi ebeveyn / yönetici yetkisine bağlayan karar (ayrı ADR, kullanıcı onayı).
2. Barındırılan Supabase geliştirme projesi: kullanıcı oluşturur / onaylar; ardından migration, SMTP ve Edge Function dağıtımı, gerçek bağlantı doğrulaması.
3. Sonraki ürün aşaması kullanıcıdan gelir (ör. sunucudan imzalı politika dağıtımı — ayrı ADR ve onay; ADR-0018 §1).
4. Eski uzak `wp-*` / `p1e1-obs011` dalları duruyor; silinmesi kullanıcı kararı.

## İlgili belgeler

[AGENTS.md](AGENTS.md) · [docs/architecture.md](docs/architecture.md) · [docs/tasks.md](docs/tasks.md) · [docs/decisions/](docs/decisions/README.md) · [docs/solutions.md](docs/solutions.md) · [supabase/README.md](supabase/README.md)
