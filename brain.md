# brain.md — Kindora güncel session durumu

> Kısa devralma notu. Konuşma dökümü değildir. Kurallar: [AGENTS.md](AGENTS.md).

## Son güncelleme

- **Tarih:** 2026-12-07 (+03, Europe/Istanbul)
- **Güncelleyen:** Claude Code — P1.E.3 (SQLite v2 kalıcılık adaptörü)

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

**TASK-010 (P1.E): E.3 tamam (macOS + Windows CI PASS); E.4 için kullanıcı onayı bekleniyor.** Plan: [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md); karar: [ADR-0016](docs/decisions/0016-yerel-kindora-kisitlamasi-poc.md) (§13 zaman modeli, §14 zaman kararları + SQLite v2).

- **E.0 / E.1 / E.2:** tamam.
- **Zaman kararı:** varsayılan `resume_across_epoch = false`. Dönem = agent süreç ömrü; dönem değişince `FREE` / `epoch_changed`. PID tek başına kimlik değildir.
- **E.3:** `crates/restriction-store` — şema v2 (yalnız `restriction_state` tablosu), tek transaction'lı geçiş, `load`/`save`/`clear`, güvenli hata davranışı. 12 test; çekirdek 23 test.
  - Agent adaptörü **kullanmıyor**; agent deposu v1'de. Gerçek veritabanı yükseltilmedi; kısıtlama **etkin değil**.
  - Eski P1.D depo kodu v2 dosyayı değiştirmeden bellek içi çalışır. O sırada geçmişi görmez ve yeni süreyi kalıcı yazmaz.
- **Başlamadı:** E.4 (DEV denetim dosyası + ACL) ve sonrası; agent entegrasyonu, IPC, ekran.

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

## Son doğrulamalar (2026-10-30)

- **macOS:** kök Rust testleri (yeni: kiralama, tek raporlayıcı, bağlantı kimliği, tek örnek, `background_helper_e2e`), masaüstü Rust 14, Vitest 42; fmt, clippy (+ SQLite'sız crate'ler için Windows hedefi), ESLint, Prettier, vue-tsc — PASS.
- **Windows CI `293e06a`:** p1a/p1b/p1c/p1d PASS. P1D betiği gerçek LocalService + paket betikleriyle çalıştı: görev → helper, masaüstü kapalıyken ölçüm, tek raporlayıcı, sonlandırma → 23 sn'de yeniden başlatma, agent yeniden başlatma, idempotent kurulum, kaldırma `1060`. Ayrıntı: [TASK-009](docs/tasks.md).

## Çalıştırılmamış testler

- P1.D isteğe bağlı: D-11 (uyku), D-12 (kullanıcı değiştirme) — NOT RUN.
- Hiçbir aşamada doğrulanmayanlar: Windows Home, %125/%150 ölçek, standart kullanıcı hesabı.

## Açık kararlar ve riskler

- **Yönetici hesap:** servis, görev ve dosyalar değiştirilebilir; tespit edilir, engellenmez (ADR-0012).
- **`conhost --headless`:** belgelenmemiş bir parametreye bağımlılık.
- **Kurtarma aralığı:** zamanlanmış denetime bağlı (en çok 5 dk).
- **BUG-011 (eski OBS-011):** düzeltildi. Gerçek oturum kapatma ile Lenovo doğrulaması isteğe bağlı, NOT RUN.
- **ADR durumları:**
  - ADR-0013/0014/0015 **Kabul edildi** (K-8, 2026-10-31); açık riskler korunur.
  - ADR-0006/0007/0011 Önerildi; ADR-0008…0010 açık.
- **BUG-012 (düzeltildi, TASK-011):** helper `UNAVAILABLE` yanıtını artık geçici sayıyor. Agent hâlâ bu yanıtları bağlantı hata bütçesine sayar (motor ~16 sn hazır olmazsa yeniden bağlanma).
- **Teslim:** kurucu ve imzalama yok. R-14 (Bootstrap 6 alfa).

## Sonraki somut adım (öneri — otomatik başlatma yetkisi değildir)

1. Kullanıcıya sor: **BUG-012** düzeltilsin mi (köprü `UNAVAILABLE` yanıtında kullanım süresini kalıcı kapatıyor; test yardımcılarında süreç temizliği yok). Ara sıra CI'ı 75 dk askıda bırakıyor.
2. Kullanıcı onayıyla **E.4 — DEV denetim dosyası + ACL doğrulaması** (saf ayrıştırma + Windows ACL testleri; agent'a bağlamadan). Agent entegrasyonu (dönem kimliği üretimi, depo v2, yedek/geri dönüş) ayrı adım.

## İlgili belgeler

[AGENTS.md](AGENTS.md) · [docs/architecture.md](docs/architecture.md) · [docs/tasks.md](docs/tasks.md) · [docs/decisions/](docs/decisions/README.md) · [docs/background/p1d-background-helper.md](docs/background/p1d-background-helper.md) · [docs/plans/p1e-proposal.md](docs/plans/p1e-proposal.md) · [docs/screen-time/p1c-screen-time.md](docs/screen-time/p1c-screen-time.md) · [docs/solutions.md](docs/solutions.md)
