# brain.md — Kindora güncel session durumu

> Kısa devralma notu. Konuşma dökümü değildir. Kurallar: [AGENTS.md](AGENTS.md).

## Son güncelleme

- **Tarih:** 2026-12-08 (+03, Europe/Istanbul)
- **Güncelleyen:** Claude Code — BUG-012 düzeltmesi (TASK-011) ve P1.E.4 (DEV denetim dosyası + Windows ACL güveni)

## Git durumu (son kontrol)

- **Branch:** `main`.
- **Prerelease'ler:**
  - `a031ab7` → `p1a-windows-test.2`
  - `2fb82cf` → `p1b-windows-test.1`
  - `584f4d1` → `p1c-windows-test.1`
  - `293e06a` → `p1d-windows-test.1`
- Güncel HEAD için `git log -1`.
- **Kimlik (depo-yerel):** `Mehmet Akar <11380904+mehmetakarim@users.noreply.github.com>`; AI attribution kapalı.

## Aktif hedef

**TASK-010 (P1.E): E.4 kodlandı ve test edildi (macOS + Windows CI); E.5 için kullanıcı onayı bekleniyor.** Plan: [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md); karar: [ADR-0016](docs/decisions/0016-yerel-kindora-kisitlamasi-poc.md) (§13 zaman modeli, §14 SQLite v2, §15 DEV denetim dosyası).

- **E.0 / E.1 / E.2:** tamam.
- **Zaman kararı:** varsayılan `resume_across_epoch = false`. Dönem = agent süreç ömrü; dönem değişince `FREE` / `epoch_changed`. PID tek başına kimlik değildir.
- **E.3:** `crates/restriction-store` — şema v2 (yalnız `restriction_state` tablosu), tek transaction'lı geçiş, `load`/`save`/`clear`, güvenli hata davranışı. 12 test; çekirdek 23 test.
  - Agent adaptörü **kullanmıyor**; agent deposu v1'de. Gerçek veritabanı yükseltilmedi; kısıtlama **etkin değil**.
  - Eski P1.D depo kodu v2 dosyayı değiştirmeden bellek içi çalışır. O sırada geçmişi görmez ve yeni süreyi kalıcı yazmaz.
- **E.4:** `crates/restriction-control` — `kindora-dev-restriction.json` katı ayrıştırıcısı ve Windows dosya güveni.
  - Şema: `kind`, `dev_only`, `version`, `action` (`apply`/`release`), `request_id`, `duration_secs` (yoksa 600, en çok 1800). Gizli anahtar yok.
  - Güven: sahip ve DACL izin listesi (SYSTEM / Administrators / TrustedInstaller), SID + erişim maskesiyle; dosya **ve** klasör. Denetimler açık tanıtıcı üzerinde; yeniden ayrıştırma noktası, sabit bağlantı ve gerçek yol uyuşmazlığı reddedilir; içerik paylaşım kilidiyle aynı tanıtıcıdan okunur.
  - LocalService özel izin olmadan okur, yazamaz. Yönetici hesap bu korumayı aşar (ADR-0012).
  - Agent crate'i **kullanmıyor**: dosya izlenmiyor, IPC komutu yok, kısıtlama **etkin değil**.
- **Başlamadı:** E.5 ve sonrası — agent entegrasyonu (dosya okuma, işlenen son `request_id`, dönem kimliği, depo v2), `GET_RESTRICTION`, ekran. Kalan işler: ADR-0016 §15.6.

**Kapanan aşamalar (geliştirme/test kabulü; üretim yayını değildir):**

- **TASK-009 (P1.D): Tamamlandı — Lenovo Acceptance PASS.**
  - D-01…D-10: 10/10 PASS (2026-10-31). D-11/D-12 isteğe bağlıydı, NOT RUN.
  - P1.D.1: kurtarma CI'da olay 107/129 ile kanıtlandı ([NOTE-010](docs/solutions.md)). Lenovo D-05 tekrarı PASS (00:29:04 planlı → 00:29:05 yeni PID).
- **TASK-008 (P1.C):** Lenovo temel kabul PASS.
  - C-11 NOT RUN.
  - Uyku 0, ölçülemeyen arttı ([NOTE-008](docs/solutions.md)).

## Gerçek durum (kısa)

- **Helper rolleri ([ADR-0015](docs/decisions/0015-bagimsiz-session-helper-ve-oturum-acilisi.md)):**
  - `kindora-helper activity`: arka plan raporlayıcısı; oturum başına tek örnek.
    - Kayıt: `%LOCALAPPDATA%\Kindora\helper\activity.log`.
    - Temiz olmayan çıkış izi; `WM_ENDSESSION` ile temiz kapanış.
  - `bridge`: masaüstü alt süreci; yalnız yedek raporlayıcı.
- **Agent:**
  - Tek raporlayıcı kiralaması: bağlantı kimliği, arka plan > köprü; kopma, susma veya konsol oturumu değişince bırakılır.
  - Raporlayıcı olayları SQLite'a yazılır; şema v1 değişmedi.
  - Bütün güç olayları kaydedilir.
- **Başlatma:**
  - Kullanıcı başına Zamanlanmış Görev `\Kindora\SessionHelper-<SID>`: `LeastPrivilege`, `InteractiveToken`, `conhost --headless`, N dk yeniden denetim, pilde çalışır.
  - Agent servisi `-AgentStartMode Auto` ile `auto`; her durumda kurtarma eylemleri kurulur.
  - Kurulum, kaldırma ve durum: `packaging/p1d/*.ps1`.
- **IPC:** yeni komut yok. `REPORT_ACTIVITY` isteğe bağlı `kind` aldı; `GET_SCREEN_TIME` `measurement.reporter` ve `competing_reports` aldı.
- **Masaüstü:**
  - Ana görünümde "Arka plan ölçümü açık / yalnız pencere açıkken / yok".
  - Teknik tanılamada raporlayıcı ayrıntıları.
  - Masaüstü arka plan helper'ını başlatmaz ve durdurmaz.
- **Kapsam dışı:** kilit, engelleme, program kapatma, uzaktan kontrol, ebeveyn yetkilendirmesi, Supabase, Flutter.
- **Ortam:** macOS 27 arm64, Rust 1.94 (workspace 1.89), Node 24 (`~/.nvm`). Windows: GitHub `windows-2022`.

## Son doğrulamalar (2026-12-08)

- **macOS:** `cargo fmt --check`, clippy (workspace + SQLite'sız crate'ler için Windows hedefi), `cargo test --workspace` PASS. `restriction-control` 31 saf test.
- **Windows CI:**
  - TASK-011 (`63b9ab8`, `main`): bug012, p1a, p1b, p1c, p1d, p1e1, p1e3 PASS.
  - E.4 (`wp-b-p1e4`): `windows-p1e4` PASS — 12 gerçek NTFS/ACL testi + gerçek LocalService süreci. Regresyon sonuçları: [TASK-010](docs/tasks.md).
- Ayrıntı ve çalıştırma bağlantıları: [docs/tasks.md](docs/tasks.md).

## Çalıştırılmamış testler

- P1.D isteğe bağlı: D-11 (uyku), D-12 (kullanıcı değiştirme) — NOT RUN.
- Hiçbir aşamada doğrulanmayanlar: Windows Home, %125/%150 ölçek, standart kullanıcı hesabı.
- E.4: Lenovo'daki `C:\Program Files\KindoraDev` sahipliği/DACL'i; ayrı standart hesapla deneme (CI'da kısıtlı belirteçle taklit edildi) — NOT RUN.

## Açık kararlar ve riskler

- **Yönetici hesap:** servis, görev ve dosyalar değiştirilebilir; tespit edilir, engellenmez (ADR-0012).
- **`conhost --headless`:** belgelenmemiş bir parametreye bağımlılık.
- **Kurtarma aralığı:** zamanlanmış denetime bağlı (en çok 5 dk).
- **BUG-011 (eski OBS-011):** düzeltildi. Gerçek oturum kapatma ile Lenovo doğrulaması isteğe bağlı, NOT RUN.
- **ADR durumları:**
  - ADR-0013/0014/0015 **Kabul edildi** (K-8, 2026-10-31); açık riskler korunur.
  - ADR-0006/0007/0011 Önerildi; ADR-0008…0010 açık.
- **BUG-012 (düzeltildi, TASK-011):** helper `UNAVAILABLE` yanıtını artık geçici sayıyor. Agent hâlâ bu yanıtları bağlantı hata bütçesine sayar (motor ~16 sn hazır olmazsa yeniden bağlanma).
- **E.4 açık riskler:** süresi dolan istek, dosya yerinde kalırsa aynı kimlikle yeniden uygulanır (agent işlenen son `request_id`'yi tutmalı); üst klasör DACL'i değerlendirilmez; kurulum betiği sahipliği açıkça ayarlamalı (aksi hâlde istek reddedilir — güvenli yön).
- **Teslim:** kurucu ve imzalama yok. R-14 (Bootstrap 6 alfa).

## Sonraki somut adım (öneri — otomatik başlatma yetkisi değildir)

1. Kullanıcı onayıyla **E.5 — agent entegrasyonu (hâlâ ekransız)**: agent'ın denetim dosyasını kendi klasöründen okuması, işlenen son `request_id`'nin kalıcı tutulması, dönem kimliği üretimi, depo v2'ye yedekli geçiş ve salt okunur `GET_RESTRICTION`. Kapsam ve sıra kullanıcı kararıdır ([ADR-0016 §15.6](docs/decisions/0016-yerel-kindora-kisitlamasi-poc.md)).
2. Uzak geçici dallar `p1e1-obs011`, `wp-a-bug012`, `wp-b-p1e4` duruyor; silinmesi kullanıcı kararı.

## İlgili belgeler

[AGENTS.md](AGENTS.md) · [docs/architecture.md](docs/architecture.md) · [docs/tasks.md](docs/tasks.md) · [docs/decisions/](docs/decisions/README.md) · [docs/background/p1d-background-helper.md](docs/background/p1d-background-helper.md) · [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md) · [docs/screen-time/p1c-screen-time.md](docs/screen-time/p1c-screen-time.md) · [docs/solutions.md](docs/solutions.md)
