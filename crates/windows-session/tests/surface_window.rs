//! P1.E.6A — gerçek Win32 tanılama penceresi (yalnız Windows; ADR-0016 §18).
//!
//! Durum kaynağı betiklidir (agent yok); pencere, UI/sorgu/watchdog iş
//! parçacıkları ve Win32 çağrıları gerçektir. Pencere normal boyutludur, odak
//! almaz ve en üstte durmaz; testler yalnız kendi oluşturduğu pencereye bakar.
//! Gerçek agent'la uçtan uca: `ci/p1e6a-restriction-surface.ps1`.
#![cfg(windows)]

use ipc_protocol::{now_ms, ActiveRestriction, RestrictionState, RestrictionStatus};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_session::surface::layout::{Monitor, Rect};
use windows_session::surface::win32::{
    primary_work_area, real_monitors, start_with, SurfaceHandle, WINDOW_CLASS, WINDOW_HEIGHT,
    WINDOW_WIDTH,
};
use windows_session::surface::{
    Observation, StatusSource, SurfaceOptions, SurfaceState, INVISIBLE_DEADLINE, MAX_PROOF_AGE,
    WATCHDOG_TERMINATE_AFTER,
};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetForegroundWindow, GetSystemMetrics, GetWindowLongW,
    GetWindowRect, IsWindowVisible, PostMessageW, SendMessageTimeoutW, GWL_EXSTYLE, GWL_STYLE,
    SMTO_ABORTIFHUNG, SM_CXSCREEN, SM_CYSCREEN, WM_CLOSE, WM_NULL, WS_CAPTION, WS_EX_NOACTIVATE,
    WS_EX_TOPMOST, WS_MAXIMIZE, WS_POPUP, WS_SYSMENU,
};

/// Süreçte tek ekran olabilir: testler sırayla çalışır.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
enum Script {
    Free,
    Disabled,
    Restricted {
        epoch: &'static str,
        id: u64,
    },
    Unavailable,
    Unsupported,
    Disconnected,
    /// `computed_at_ms` 30 sn eski.
    Stale,
    /// Kalan süre 0: tutarsız yanıt.
    Invalid,
}

struct Scripted(Arc<Mutex<Script>>);

impl StatusSource for Scripted {
    fn poll(&mut self) -> Observation {
        let now = now_ms();
        let restricted = |epoch: &str, id, remaining_ms, computed_at_ms| RestrictionStatus {
            state: RestrictionState::Restricted,
            active: Some(ActiveRestriction {
                reason: "dev_file".into(),
                request_id: id,
                remaining_ms,
                hard_deadline_ms: now + 600_000,
            }),
            agent_epoch: Some(epoch.into()),
            ..RestrictionStatus::inactive(RestrictionState::Free, None, computed_at_ms)
        };
        let status = match self.0.lock().unwrap().clone() {
            Script::Disconnected => return Observation::Disconnected("scripted".into()),
            Script::Free => RestrictionStatus {
                agent_epoch: Some("aaaaaaaa".into()),
                ..RestrictionStatus::inactive(RestrictionState::Free, None, now)
            },
            Script::Disabled => {
                RestrictionStatus::inactive(RestrictionState::Disabled, Some("not_enabled"), now)
            }
            Script::Restricted { epoch, id } => restricted(epoch, id, 600_000, now),
            Script::Unavailable => RestrictionStatus::unavailable("engine_not_ready"),
            Script::Unsupported => {
                RestrictionStatus::inactive(RestrictionState::Unsupported, None, now)
            }
            Script::Stale => restricted("aaaaaaaa", 42, 600_000, now - 30_000),
            Script::Invalid => restricted("aaaaaaaa", 42, 0, now),
        };
        Observation::Status {
            status,
            rtt: Duration::from_micros(50),
        }
    }
}

fn find_window() -> Option<HWND> {
    let class: Vec<u16> = WINDOW_CLASS.encode_utf16().chain(Some(0)).collect();
    // SAFETY: sınıf adıyla arama; yalnız bu sürecin kaydettiği sınıf.
    let hwnd = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    (!hwnd.is_null()).then_some(hwnd)
}

fn visible() -> bool {
    // SAFETY: durum sorgusu.
    find_window().is_some_and(|h| unsafe { IsWindowVisible(h) } != 0)
}

/// Koşul sağlanana kadar bekler; geçen süreyi döndürür.
fn wait(what: &str, timeout: Duration, mut done: impl FnMut() -> bool) -> Duration {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < timeout,
            "zaman aşımı ({timeout:?}): {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    started.elapsed()
}

struct Rig {
    script: Arc<Mutex<Script>>,
    handle: Option<SurfaceHandle>,
    terminated_at: Arc<AtomicU64>,
    /// Watchdog "sonlandır" dediği anda pencere görünür müydü.
    visible_at_termination: Arc<AtomicBool>,
    base: Instant,
    stall: PathBuf,
    /// Varken takılma bayraklarını izleyen tanılama iş parçacığı takılır.
    diag: PathBuf,
}

impl Rig {
    /// `stall_ui` / `stall_query`: takılma dosyası hangi iş parçacığını durdurur.
    fn start(name: &str, stall_ui: bool, stall_query: bool) -> Rig {
        Rig::start_sized(name, stall_ui, stall_query, false)
    }

    /// `full_size`: P1.E.6B.1 tam boyutlu görünüm (yalnız DEV/CI bayrağı).
    fn start_sized(name: &str, stall_ui: bool, stall_query: bool, full_size: bool) -> Rig {
        Rig::start_opts(
            name,
            stall_ui,
            stall_query,
            SurfaceOptions {
                full_size,
                ..SurfaceOptions::default()
            },
        )
    }

    /// `base`: görünüm seçenekleri (takılma dosyaları burada eklenir).
    fn start_opts(name: &str, stall_ui: bool, stall_query: bool, base_opts: SurfaceOptions) -> Rig {
        assert!(find_window().is_none(), "önceki testten pencere kalmış");
        let script = Arc::new(Mutex::new(Script::Free));
        let stall =
            std::env::temp_dir().join(format!("kindora-e6a-{}-{name}.stall", std::process::id()));
        let _ = std::fs::remove_file(&stall);
        let diag =
            std::env::temp_dir().join(format!("kindora-e6a-{}-{name}.diag", std::process::id()));
        let _ = std::fs::remove_file(&diag);
        let opts = SurfaceOptions {
            stall_ui: stall_ui.then(|| stall.clone()),
            stall_query: stall_query.then(|| stall.clone()),
            stall_diag: (stall_ui || stall_query).then(|| diag.clone()),
            ..base_opts
        };
        let base = Instant::now();
        let terminated_at = Arc::new(AtomicU64::new(0));
        let visible_at_termination = Arc::new(AtomicBool::new(false));
        let (flag, file, seen) = (
            terminated_at.clone(),
            stall.clone(),
            visible_at_termination.clone(),
        );
        // Test süreci öldürülmez: "sonlandır" kararı kaydedilir ve takılma
        // kaldırılır (gerçek sonlandırma CI betiğinde sınanır).
        let terminate = Arc::new(move || {
            // Takılma kaldırılmadan ÖNCE ölçülür: sonra UI pencereyi kapatır.
            seen.store(visible(), Ordering::SeqCst);
            flag.store(base.elapsed().as_millis() as u64 + 1, Ordering::SeqCst);
            let _ = std::fs::remove_file(&file);
        });
        let handle = start_with(Box::new(Scripted(script.clone())), opts, terminate).unwrap();
        Rig {
            script,
            handle: Some(handle),
            terminated_at,
            visible_at_termination,
            base,
            stall,
            diag,
        }
    }

    fn set(&self, s: Script) {
        *self.script.lock().unwrap() = s;
    }

    fn handle(&self) -> &SurfaceHandle {
        self.handle.as_ref().unwrap()
    }

    /// Pencerenin görünmesi ile iç durumun güncellenmesi aynı UI adımında ama
    /// ayrı anlarda olur; durum kısa süre beklenir.
    fn expect_state(&self, want: SurfaceState, what: &str) {
        wait(what, Duration::from_secs(2), || {
            self.handle().state() == want
        });
    }

    fn show(&self, id: u64) -> Duration {
        self.set(Script::Restricted {
            epoch: "aaaaaaaa",
            id,
        });
        wait("pencere açılmadı", Duration::from_secs(5), visible)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.stall);
        let _ = std::fs::remove_file(&self.diag);
        // Başarısız testte de iş parçacıkları durur ve pencere kapanır.
        self.handle.take();
    }
}

const RESTRICTED: Script = Script::Restricted {
    epoch: "aaaaaaaa",
    id: 42,
};

#[test]
fn window_follows_only_trusted_restricted_state_and_is_harmless() {
    let _serial = serial();
    let rig = Rig::start("lifecycle", false, false);

    // 1. Başlangıçta ve FREE iken pencere yok.
    std::thread::sleep(Duration::from_millis(1500));
    assert!(find_window().is_none());
    assert_eq!(rig.handle().stats().windows_created, 0);

    // 2. RESTRICTED → pencere açılır.
    let opened = rig.show(42);
    println!("açılma gecikmesi: {opened:?}");
    assert!(opened < Duration::from_secs(3));
    rig.expect_state(SurfaceState::Visible, "beklenen durum");
    let hwnd = find_window().unwrap();
    // Zararsızlık: normal boyut, tam ekran/en üstte değil, odak almadı,
    // başlık çubuğu ve kapatma düğmesi var.
    // SAFETY: kendi penceremizin özellikleri okunur.
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        assert_eq!(ex & WS_EX_TOPMOST, 0, "pencere en üstte olmamalı");
        assert_ne!(ex & WS_EX_NOACTIVATE, 0);
        assert_eq!(style & WS_CAPTION, WS_CAPTION);
        assert_ne!(style & WS_SYSMENU, 0, "kapatma düğmesi olmalı");
        assert_eq!(style & WS_POPUP, 0);
        assert_eq!(style & WS_MAXIMIZE, 0);
        let mut rc: RECT = std::mem::zeroed();
        assert_ne!(GetWindowRect(hwnd, &mut rc), 0);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        assert_eq!((w, h), (WINDOW_WIDTH, WINDOW_HEIGHT));
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        assert!(
            w < sw && h < sh,
            "pencere ekranı kaplamamalı ({w}x{h} / {sw}x{sh})"
        );
        assert_ne!(GetForegroundWindow(), hwnd, "pencere odağı almamalı");
    }

    // 15. Aynı durumda yeniden pencere oluşturulmaz.
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(find_window(), Some(hwnd));
    assert_eq!(rig.handle().stats().windows_created, 1);

    // 3. FREE → kapanır (yok edilir; gizli pencere kalmaz).
    rig.set(Script::Free);
    let closed = wait("FREE ile kapanmadı", Duration::from_secs(5), || {
        find_window().is_none()
    });
    println!("kapanma gecikmesi (FREE): {closed:?}");
    rig.expect_state(SurfaceState::Hidden, "beklenen durum");

    // 4, 5, 6, 9, 10 ve bağlantı kaybı: açık pencere kalkar, kapalıyken açılmaz.
    let mut created = 1;
    for (name, bad, state) in [
        ("DISABLED", Script::Disabled, SurfaceState::Hidden),
        (
            "UNAVAILABLE",
            Script::Unavailable,
            SurfaceState::Unavailable,
        ),
        (
            "UNSUPPORTED",
            Script::Unsupported,
            SurfaceState::Unavailable,
        ),
        (
            "bağlantı yok",
            Script::Disconnected,
            SurfaceState::Unavailable,
        ),
        (
            "bayat anlık görüntü",
            Script::Stale,
            SurfaceState::Unavailable,
        ),
        ("bozuk yanıt", Script::Invalid, SurfaceState::Unavailable),
    ] {
        rig.set(bad.clone());
        std::thread::sleep(Duration::from_millis(1500));
        assert!(find_window().is_none(), "{name}: pencere açılmamalı");
        rig.set(RESTRICTED);
        wait(name, Duration::from_secs(5), visible);
        created += 1;
        rig.set(bad);
        let t = wait(name, Duration::from_secs(5), || find_window().is_none());
        println!("kapanma gecikmesi ({name}): {t:?}");
        assert!(t < Duration::from_secs(3), "{name}: {t:?}");
        rig.expect_state(state, name);
    }
    assert_eq!(rig.handle().stats().windows_created, created);
    assert_eq!(rig.handle().stats().windows_closed, created);

    // 8. Agent yeniden başladı (yeni dönem): açık pencere önce kapanır.
    rig.set(RESTRICTED);
    wait("yeniden açılmadı", Duration::from_secs(5), visible);
    let before = rig.handle().stats().windows_created;
    rig.set(Script::Restricted {
        epoch: "bbbbbbbb",
        id: 43,
    });
    wait("yeni dönemde yeni pencere", Duration::from_secs(8), || {
        rig.handle().stats().windows_created == before + 1 && visible()
    });
    assert_eq!(rig.handle().stats().windows_closed, before);
    assert_eq!(rig.handle().terminations(), 0);

    // 13. Durdurma: pencere kalmaz.
    drop(rig);
    assert!(find_window().is_none(), "durdurmadan sonra pencere kaldı");
}

#[test]
fn user_can_close_the_window_and_it_stays_closed_for_that_restriction() {
    let _serial = serial();
    let rig = Rig::start("dismiss", false, false);
    rig.show(42);
    let hwnd = find_window().unwrap();
    // Kapatma düğmesinin gönderdiği ileti.
    // SAFETY: kendi penceremize ileti.
    unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
    wait("kullanıcı kapatamadı", Duration::from_secs(3), || {
        find_window().is_none()
    });
    // Kaynak hâlâ RESTRICTED: pencere bu kısıtlama için yeniden açılmaz.
    std::thread::sleep(Duration::from_secs(3));
    assert!(find_window().is_none());
    rig.expect_state(SurfaceState::Hidden, "beklenen durum");
    let s = rig.handle().stats();
    assert_eq!((s.windows_created, s.dismissed_by_user), (1, 1));
    // Yeni bir kısıtlama yeniden gösterilir.
    rig.show(43);
    assert_eq!(rig.handle().stats().windows_created, 2);
}

#[test]
fn stalled_query_thread_cannot_keep_the_window_open() {
    let _serial = serial();
    let rig = Rig::start("query", false, true);
    rig.show(42);
    // Sorgu iş parçacığı takılır; kaynak RESTRICTED demeye devam edecekti.
    std::fs::write(&rig.stall, b"stall").unwrap();
    let t = wait(
        "sorgu takılınca pencere kalkmadı",
        INVISIBLE_DEADLINE,
        || find_window().is_none(),
    );
    println!("sorgu takılması → kapanış: {t:?}");
    // UI iş parçacığı kanıtın yaşına bakarak kendisi kapatır; watchdog'a gerek kalmaz.
    assert!(t < MAX_PROOF_AGE + Duration::from_secs(3), "{t:?}");
    assert_eq!(rig.handle().terminations(), 0);
    rig.expect_state(SurfaceState::Unavailable, "beklenen durum");
    // Takılma biter: doğrulanmış yeni anlık görüntüyle yeniden gösterilir.
    std::fs::remove_file(&rig.stall).unwrap();
    wait("sorgu dönünce açılmadı", Duration::from_secs(8), visible);
}

#[test]
fn stalled_ui_thread_is_caught_by_the_watchdog_within_the_deadline() {
    let _serial = serial();
    let rig = Rig::start("ui", true, false);
    rig.show(42);
    // UI iş parçacığı takılır (ileti işlemez), ardından güvenilir durum kaybolur.
    std::fs::write(&rig.stall, b"stall").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let lost_at = rig.base.elapsed();
    rig.set(Script::Disconnected);
    // UI pencereyi kapatamaz; watchdog süreci sonlandırma kararı verir.
    wait("watchdog karar vermedi", INVISIBLE_DEADLINE, || {
        rig.terminated_at.load(Ordering::SeqCst) != 0
    });
    let decided = Duration::from_millis(rig.terminated_at.load(Ordering::SeqCst) - 1) - lost_at;
    println!("UI takılması: durum kaybı → watchdog sonlandırma kararı: {decided:?}");
    assert!(decided < INVISIBLE_DEADLINE, "{decided:?}");
    assert!(
        decided + Duration::from_secs(1) >= WATCHDOG_TERMINATE_AFTER,
        "watchdog erken davrandı: {decided:?}"
    );
    assert!(
        rig.visible_at_termination.load(Ordering::SeqCst),
        "UI takılıyken pencere, watchdog karar verene kadar görünür kalır"
    );
    // Bu testte sonlandırma yerine takılma kaldırılır: UI toparlanır ve kapatır.
    wait("pencere kalkmadı", Duration::from_secs(5), || {
        find_window().is_none()
    });
    assert!(rig.handle().terminations() >= 1);
}

/// Pencerenin ileti döngüsü `timeout` içinde yanıt veriyor mu (işletim
/// sisteminin gözünden; sürecin kendi bildirimine güvenmez).
fn responds(hwnd: HWND, timeout: Duration) -> bool {
    let mut result = 0usize;
    // SAFETY: kendi penceremiz; çağrı en çok `timeout` kadar bekler.
    unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG,
            timeout.as_millis() as u32,
            &mut result,
        ) != 0
    }
}

/// OBS-016 — yanlış pozitif: tanılama (bayrak dosyası) iş parçacığı takılır,
/// UI ileti döngüsü sağlıklı kalır. Pencere aynı kalır, UI yaşı büyümez.
#[test]
fn a_stalled_diagnostics_thread_does_not_stall_the_ui() {
    let _serial = serial();
    let rig = Rig::start("diag", true, false);
    rig.show(42);
    let hwnd = find_window().expect("pencere");
    let beats = rig.handle().beat_source();
    // Tanılama iş parçacığı 5 sn takılır (yavaş dosya sistemi benzetimi).
    std::fs::write(&rig.diag, b"stall").unwrap();
    std::thread::sleep(Duration::from_millis(300));
    // Takılıyken UI takılma bayrağı da konur: izleyen iş parçacığı donmuş
    // olduğundan UI bunu görmemelidir.
    std::fs::write(&rig.stall, b"stall").unwrap();
    let started = Instant::now();
    let mut worst_age = 0u64;
    let mut worst_reply = Duration::ZERO;
    while started.elapsed() < Duration::from_secs(5) {
        let b = beats.beat();
        worst_age = worst_age.max(b.ui_age_ms);
        assert!(b.visible, "pencere kayboldu");
        assert!(b.ui_age_ms < 1_000, "UI yaşı büyüdü: {} ms", b.ui_age_ms);
        let asked = Instant::now();
        assert!(
            responds(hwnd, Duration::from_millis(1_000)),
            "ileti döngüsü yanıt vermedi"
        );
        worst_reply = worst_reply.max(asked.elapsed());
        assert_eq!(find_window(), Some(hwnd), "pencere yeniden oluşturuldu");
        std::thread::sleep(Duration::from_millis(100));
    }
    let m = rig.handle().ui_metrics();
    println!(
        "tanılama takılı 5 sn: en yüksek UI yaşı {worst_age} ms, en yavaş ileti yanıtı {worst_reply:?}, ölçümler {m:?}"
    );
    assert_eq!(m.injected_stalls, 0, "UI bayrağı görmemeliydi");
    assert!(m.gap_max_ms < 1_000, "{m:?}");
    assert_eq!(rig.handle().terminations(), 0);
    assert_eq!(rig.handle().stats().windows_created, 1);
    // Tanılama iş parçacığı toparlanır: bekleyen UI takılma bayrağını şimdi
    // görür ve UI **gerçekten** takılır (denetim: aşağıdaki test).
    std::fs::remove_file(&rig.diag).unwrap();
    wait("UI takılmadı", Duration::from_secs(5), || {
        beats.beat().ui_age_ms > 1_000
    });
    std::fs::remove_file(&rig.stall).unwrap();
    wait("UI toparlanmadı", Duration::from_secs(5), || {
        beats.beat().ui_age_ms < 500
    });
    assert_eq!(rig.handle().ui_metrics().injected_stalls, 1);
}

/// OBS-016 — gerçek pozitif: UI ileti döngüsü 4 sn gerçekten takılır. UI yaşı
/// 3 sn eşiğini aşar ve işletim sistemi de pencereyi yanıtsız görür. (Dış
/// gözetmenin bu değerle süreci sonlandırması: `surface_supervisor.rs` ve
/// `ci/p1e6b0b-watchdog.ps1`.)
#[test]
fn a_really_stalled_ui_loop_is_reported_as_stalled() {
    let _serial = serial();
    let rig = Rig::start("realstall", true, false);
    rig.show(42);
    let hwnd = find_window().expect("pencere");
    let beats = rig.handle().beat_source();
    assert!(responds(hwnd, Duration::from_millis(1_000)));
    std::fs::write(&rig.stall, b"stall").unwrap();
    let started = Instant::now();
    let over = wait("UI yaşı eşiği aşmadı", Duration::from_secs(6), || {
        beats.beat().ui_age_ms > 3_000
    });
    assert!(
        !responds(hwnd, Duration::from_millis(300)),
        "takılı döngü yanıt verdi"
    );
    assert!(beats.beat().visible, "pencere takılıyken görünür kalır");
    while started.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(50));
    }
    std::fs::remove_file(&rig.stall).unwrap();
    wait("UI toparlanmadı", Duration::from_secs(5), || {
        beats.beat().ui_age_ms < 500
    });
    println!("gerçek takılma: UI yaşı 3 sn eşiğini {over:?} sonra aştı");
    assert!(over >= Duration::from_millis(2_800), "{over:?}");
    assert!(over < Duration::from_millis(4_000), "{over:?}");
    assert!(responds(hwnd, Duration::from_millis(1_000)));
    let m = rig.handle().ui_metrics();
    assert_eq!(m.injected_stalls, 1);
    assert!(
        m.gap_max_ms < 1_000,
        "bilerek takılma dağılıma katılmaz: {m:?}"
    );
}

/// Takılma bayrağı verilmediğinde UI adımları düzenlidir ve hiçbir tanılama
/// iş parçacığı dosya yoklamaz.
#[test]
fn a_healthy_ui_loop_keeps_ticking_without_gaps() {
    let _serial = serial();
    let rig = Rig::start("healthy", false, false);
    rig.show(42);
    std::thread::sleep(Duration::from_secs(3));
    let m = rig.handle().ui_metrics();
    println!("sağlıklı döngü 3 sn: {m:?}");
    assert!(m.ticks >= 10, "{m:?}");
    assert!(m.gap_max_ms < 1_000, "{m:?}");
    assert_eq!(m.injected_stalls, 0);
    assert_eq!(m.gap_buckets[3] + m.gap_buckets[4], 0, "{m:?}");
}

// ---- P1.E.6B.1: tek monitörde, en üstte olmayan tam boyutlu görünüm ---------

/// Tam boyutlu görünüm birincil monitörün çalışma alanını kaplar; `TOPMOST`
/// değildir, odak almaz, başlık çubuğu ve kapatma düğmesi vardır; kullanıcı
/// kapatabilir ve aynı kısıtlama için yeniden açılmaz.
#[test]
fn full_size_window_covers_the_primary_work_area_and_stays_harmless() {
    let _serial = serial();
    let rig = Rig::start_sized("full", false, false, true);
    std::thread::sleep(Duration::from_millis(1200));
    assert!(find_window().is_none(), "FREE iken pencere yok");
    // SAFETY: durum sorgusu.
    let foreground_before = unsafe { GetForegroundWindow() };
    let opened = rig.show(42);
    println!("tam boyut açılma gecikmesi: {opened:?}");
    rig.expect_state(SurfaceState::Visible, "beklenen durum");
    let hwnd = find_window().unwrap();
    let area = primary_work_area().expect("çalışma alanı okunamadı");
    // SAFETY: kendi penceremizin özellikleri okunur.
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        assert_eq!(ex & WS_EX_TOPMOST, 0, "pencere en üstte olmamalı");
        assert_ne!(ex & WS_EX_NOACTIVATE, 0, "odak almamalı");
        assert_eq!(style & WS_CAPTION, WS_CAPTION, "başlık çubuğu olmalı");
        assert_ne!(style & WS_SYSMENU, 0, "kapatma düğmesi olmalı");
        assert_eq!(style & WS_POPUP, 0, "çerçevesiz (popup) olmamalı");
        let mut rc: RECT = std::mem::zeroed();
        assert_ne!(GetWindowRect(hwnd, &mut rc), 0);
        let got = (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top);
        println!("tam boyut pencere {got:?}, çalışma alanı {area:?}");
        assert_eq!(
            got, area,
            "pencere birincil monitörün çalışma alanını kaplamalı"
        );
        assert_ne!(GetForegroundWindow(), hwnd, "pencere odağı almamalı");
        assert_eq!(
            GetForegroundWindow(),
            foreground_before,
            "ön plandaki pencere değişmemeli"
        );
    }
    assert!(responds(hwnd, Duration::from_millis(1_000)));
    // Kalan süre her saniye yeniden çizilir; pencere yeniden oluşturulmaz.
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(find_window(), Some(hwnd));
    assert_eq!(rig.handle().stats().windows_created, 1);
    let m = rig.handle().ui_metrics();
    println!("tam boyut UI ölçümleri: {m:?}");
    assert!(m.gap_max_ms < 1_000, "{m:?}");
    // Kullanıcı normal yöntemle kapatır; aynı kısıtlama için yeniden açılmaz.
    // SAFETY: kendi penceremize kapatma isteği.
    unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
    wait("kapanmadı", Duration::from_secs(3), || {
        find_window().is_none()
    });
    std::thread::sleep(Duration::from_secs(4));
    assert!(
        find_window().is_none(),
        "aynı kısıtlama için yeniden açıldı"
    );
    assert_eq!(rig.handle().stats().windows_created, 1);
    assert_eq!(rig.handle().stats().dismissed_by_user, 1);
}

/// Tam boyutlu görünümde de yalnız güvenilir `RESTRICTED` pencereyi açık tutar:
/// diğer her durum pencereyi kaldırır (fail-open); bayraksız varsayılan normal
/// boyuttur.
#[test]
fn full_size_window_fails_open_like_the_normal_window() {
    let _serial = serial();
    let rig = Rig::start_sized("fullopen", false, false, true);
    let mut id = 100;
    for (name, script) in [
        ("FREE", Script::Free),
        ("DISABLED", Script::Disabled),
        ("UNAVAILABLE", Script::Unavailable),
        ("UNSUPPORTED", Script::Unsupported),
        ("agent kaybı", Script::Disconnected),
        ("bayat anlık görüntü", Script::Stale),
        ("geçersiz yanıt", Script::Invalid),
    ] {
        id += 1;
        rig.show(id);
        rig.set(script);
        let t = wait(name, INVISIBLE_DEADLINE, || find_window().is_none());
        println!("tam boyut, {name} → kapanış: {t:?}");
        assert!(t < INVISIBLE_DEADLINE, "{name}: {t:?}");
    }
    // Dönem değişimi (agent yeniden başladı): eski pencere kalkar.
    rig.show(200);
    rig.set(Script::Restricted {
        epoch: "bbbbbbbb",
        id: 1,
    });
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(rig.handle().terminations(), 0);
    drop(rig);
    assert!(find_window().is_none());
    // Bayraksız varsayılan: normal boyut.
    let rig = Rig::start("fulldefault", false, false);
    rig.show(42);
    let hwnd = find_window().unwrap();
    // SAFETY: kendi penceremizin özellikleri okunur.
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut rc);
        assert_eq!(
            (rc.right - rc.left, rc.bottom - rc.top),
            (WINDOW_WIDTH, WINDOW_HEIGHT)
        );
    }
}

// ---------------------------------------------------------------------------
// P1.E.6B.2 — monitör başına pencere, DPI ve ekran düzeni değişiklikleri
// (ADR-0016 §24). Pencereler ve Win32 çağrıları gerçektir; monitör düzeni
// benzetim dosyasından gelir (CI'da tek sanal ekran vardır). Benzetilen
// monitörler gerçek çalışma alanının parçalarıdır. Gerçek ikinci monitör,
// gerçek ölçek değişikliği ve gerçek tak-çıkar burada SINANMAZ.
// ---------------------------------------------------------------------------

/// Bu sürecin ekran pencereleri: (tanıtıcı, sol, üst, genişlik, yükseklik).
fn windows() -> Vec<(HWND, Rect)> {
    let class: Vec<u16> = WINDOW_CLASS.encode_utf16().chain(Some(0)).collect();
    let mut out = Vec::new();
    let mut prev: HWND = std::ptr::null_mut();
    loop {
        // SAFETY: sınıf adıyla sıralı arama; yalnız bu sürecin kaydettiği sınıf.
        let h =
            unsafe { FindWindowExW(std::ptr::null_mut(), prev, class.as_ptr(), std::ptr::null()) };
        if h.is_null() {
            break;
        }
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        // SAFETY: çıktı işaretçisi geçerli.
        unsafe { GetWindowRect(h, &mut rc) };
        out.push((
            h,
            Rect {
                x: rc.left,
                y: rc.top,
                w: rc.right - rc.left,
                h: rc.bottom - rc.top,
            },
        ));
        prev = h;
    }
    out.sort_by_key(|(_, r)| (r.x, r.y));
    out
}

fn rects() -> Vec<Rect> {
    windows().into_iter().map(|(_, r)| r).collect()
}

/// Benzetim dosyası: yazılırken yarım okunmasın diye geçici addan taşınır.
struct Displays(PathBuf);

impl Displays {
    fn new(name: &str) -> Displays {
        let p = std::env::temp_dir().join(format!(
            "kindora-e6b2-{}-{name}.displays",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        Displays(p)
    }

    fn set(&self, monitors: &[Monitor]) {
        let mut text = String::new();
        if monitors.is_empty() {
            text.push_str("none\n");
        }
        for m in monitors {
            text.push_str(&format!(
                "{} {} {} {} {} {}{}\n",
                m.name,
                m.work.x,
                m.work.y,
                m.work.w,
                m.work.h,
                m.dpi,
                if m.primary { " primary" } else { "" }
            ));
        }
        let tmp = self.0.with_extension("tmp");
        std::fs::write(&tmp, text).unwrap();
        // Okuyan iş parçacığı dosyayı o an açık tutuyorsa yeniden denenir.
        let mut tries = 0;
        while let Err(e) = std::fs::rename(&tmp, &self.0) {
            tries += 1;
            assert!(tries < 50, "benzetim dosyası yazılamadı: {e}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn remove(&self) {
        let _ = std::fs::remove_file(&self.0);
    }

    fn opts(&self, all_monitors: bool) -> SurfaceOptions {
        SurfaceOptions {
            full_size: true,
            all_monitors,
            display_file: Some(self.0.clone()),
            ..SurfaceOptions::default()
        }
    }
}

impl Drop for Displays {
    fn drop(&mut self) {
        self.remove();
    }
}

fn mon(name: &str, r: Rect, dpi: u32, primary: bool) -> Monitor {
    Monitor {
        name: name.into(),
        work: r,
        dpi,
        primary,
    }
}

/// Gerçek birincil çalışma alanının parçası: `from`–`to` (yüzde, yatay).
fn slice(from: i32, to: i32) -> Rect {
    let (x, y, w, h) = primary_work_area().expect("çalışma alanı okunamadı");
    Rect {
        x: x + w * from / 100,
        y,
        w: w * to / 100 - w * from / 100,
        h,
    }
}

fn wait_rects(what: &str, want: &[Rect]) -> Duration {
    let mut want = want.to_vec();
    want.sort_by_key(|r| (r.x, r.y));
    let started = Instant::now();
    while rects() != want {
        assert!(
            started.elapsed() < Duration::from_secs(6),
            "zaman aşımı: {what}; pencereler {:?}, beklenen {want:?}",
            rects()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    started.elapsed()
}

fn assert_harmless(hwnd: HWND) {
    // SAFETY: kendi penceremizin özellikleri okunur.
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        assert_eq!(ex & WS_EX_TOPMOST, 0, "pencere en üstte olmamalı");
        assert_ne!(ex & WS_EX_NOACTIVATE, 0, "odak almamalı");
        assert_eq!(style & WS_CAPTION, WS_CAPTION, "başlık çubuğu olmalı");
        assert_ne!(style & WS_SYSMENU, 0, "kapatma düğmesi olmalı");
        assert_eq!(style & WS_POPUP, 0, "çerçevesiz (popup) olmamalı");
        assert_ne!(IsWindowVisible(hwnd), 0);
        assert_ne!(GetForegroundWindow(), hwnd, "pencere odağı almamalı");
    }
}

/// İki (farklı ölçekli) monitör: monitör başına bir pencere, her biri yalnız
/// kendi çalışma alanında; hiçbiri en üstte değil, odak almıyor, kapatılabilir.
#[test]
fn all_monitors_opens_one_harmless_window_per_work_area() {
    let _serial = serial();
    let d = Displays::new("two");
    let (a, b) = (slice(0, 60), slice(60, 100));
    d.set(&[mon("SIM2", b, 96, false), mon("SIM1", a, 120, true)]);
    let rig = Rig::start_opts("two", false, false, d.opts(true));
    std::thread::sleep(Duration::from_millis(1200));
    assert!(find_window().is_none(), "FREE iken pencere yok");
    // SAFETY: durum sorgusu.
    let foreground_before = unsafe { GetForegroundWindow() };
    rig.show(42);
    let opened = wait_rects("iki pencere", &[a, b]);
    println!("iki monitör: pencereler {:?} ({opened:?})", rects());
    rig.expect_state(SurfaceState::Visible, "beklenen durum");
    let wins = windows();
    assert_eq!(wins.len(), 2);
    for (h, _) in &wins {
        assert_harmless(*h);
        assert!(responds(*h, Duration::from_millis(1_000)));
    }
    assert!(!a.overlaps(&b) && !wins[0].1.overlaps(&wins[1].1), "taşma");
    // SAFETY: durum sorgusu.
    assert_eq!(unsafe { GetForegroundWindow() }, foreground_before);
    // Küme tek ekrandır: bir "ekran", iki pencere.
    let s = rig.handle().stats();
    assert_eq!((s.windows_created, s.windows_closed), (1, 0));
    wait("pencere sayacı", Duration::from_secs(2), || {
        rig.handle().ui_metrics().monitor_windows_created >= 2
    });
    let m = rig.handle().ui_metrics();
    assert_eq!(m.monitor_windows_created, 2, "{m:?}");
    // Geri sayım yenilenirken pencereler yeniden oluşturulmaz, taşınmaz.
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(
        windows().iter().map(|w| w.0).collect::<Vec<_>>(),
        wins.iter().map(|w| w.0).collect::<Vec<_>>()
    );
    let m = rig.handle().ui_metrics();
    assert_eq!(
        (
            m.monitor_windows_created,
            m.monitor_windows_moved,
            m.layout_changes
        ),
        (2, 0, 0),
        "{m:?}"
    );
    assert!(m.gap_max_ms < 1_000, "{m:?}");
    rig.set(Script::Free);
    wait("FREE ile kapanmadı", Duration::from_secs(5), || {
        windows().is_empty()
    });
    assert_eq!(rig.handle().stats().windows_closed, 1);
    assert_eq!(rig.handle().terminations(), 0);
}

/// Benzetim dosyası yokken düzen Windows'tan okunur: etkin her monitöre bir
/// pencere; birincil monitörünki onun çalışma alanını kaplar.
#[test]
fn all_monitors_uses_the_real_monitors_of_the_machine() {
    let _serial = serial();
    let real = real_monitors();
    println!("gerçek monitörler: {real:?}");
    assert!(!real.is_empty(), "monitör sayımı boş döndü");
    assert_eq!(real.iter().filter(|m| m.primary).count(), 1);
    let rig = Rig::start_opts(
        "real",
        false,
        false,
        SurfaceOptions {
            all_monitors: true,
            ..SurfaceOptions::default()
        },
    );
    rig.show(42);
    let want: Vec<Rect> = real.iter().map(|m| m.work).collect();
    wait_rects("gerçek monitörlerin pencereleri", &want);
    let (x, y, w, h) = primary_work_area().unwrap();
    assert!(rects().contains(&Rect { x, y, w, h }), "{:?}", rects());
    for (h, _) in windows() {
        assert_harmless(h);
    }
}

/// Monitör ekleme/çıkarma, çözünürlük, ölçek, görev çubuğu ve ana monitör
/// değişiklikleri: pencereler yeniden yerleşir; ekran (ve süreç) yeniden
/// başlamaz; geride monitörü olmayan pencere kalmaz.
#[test]
fn layout_changes_rearrange_the_windows_without_restarting_the_surface() {
    let _serial = serial();
    let d = Displays::new("dyn");
    let whole = slice(0, 100);
    d.set(&[mon("SIM1", whole, 96, true)]);
    let rig = Rig::start_opts("dyn", false, false, d.opts(true));
    rig.show(42);
    wait_rects("tek monitör", &[whole]);
    let first = windows()[0].0;

    // İkinci monitör bağlandı.
    let (a, b) = (slice(0, 50), slice(50, 100));
    d.set(&[mon("SIM1", a, 96, true), mon("SIM2", b, 96, false)]);
    let t = wait_rects("ikinci monitör eklendi", &[a, b]);
    println!("monitör eklendi → yeniden yerleşim: {t:?}");
    let two = windows();
    assert_eq!(
        two[0].0, first,
        "var olan pencere taşınır, yeniden oluşturulmaz"
    );
    let second = two[1].0;

    // Çözünürlük ve ölçek değişti; görev çubuğu büyüdü (çalışma alanı kısaldı).
    let a2 = Rect {
        h: a.h - 40,
        ..slice(0, 70)
    };
    let b2 = Rect {
        y: b.y + 24,
        h: b.h - 24,
        ..slice(70, 100)
    };
    d.set(&[mon("SIM1", a2, 144, true), mon("SIM2", b2, 120, false)]);
    let t = wait_rects("çözünürlük / ölçek / görev çubuğu", &[a2, b2]);
    println!("çözünürlük, ölçek, çalışma alanı → yeniden yerleşim: {t:?}");
    assert_eq!(
        windows().iter().map(|w| w.0).collect::<Vec<_>>(),
        vec![first, second]
    );
    for (h, _) in windows() {
        assert_harmless(h);
        assert!(responds(h, Duration::from_millis(1_000)));
    }

    // Ana monitör değişti (adlar aynı, alanlar yer değiştirdi).
    d.set(&[mon("SIM2", a, 96, true), mon("SIM1", b, 96, false)]);
    wait_rects("ana monitör değişti", &[a, b]);
    let swapped = windows();
    assert_eq!((swapped[0].0, swapped[1].0), (second, first));

    // İkinci monitör çıkarıldı: penceresi yok edilir, kalan yerinde durur.
    d.set(&[mon("SIM1", whole, 96, true)]);
    let t = wait_rects("ikinci monitör çıkarıldı", &[whole]);
    println!("monitör çıkarıldı → pencere kalktı: {t:?}");
    assert_eq!(windows()[0].0, first);

    // Bütün monitörler değişti: yeni pencere açılmadan eskisi kalkmaz.
    let c = slice(20, 80);
    d.set(&[mon("SIM9", c, 96, true)]);
    wait_rects("monitörler değişti", &[c]);
    assert_ne!(windows()[0].0, first);
    rig.expect_state(SurfaceState::Visible, "beklenen durum");

    // Baştan beri tek "ekran": hiç kapanmadı, watchdog hiç öldürmedi.
    let s = rig.handle().stats();
    assert_eq!((s.windows_created, s.windows_closed), (1, 0), "{s:?}");
    assert_eq!(rig.handle().terminations(), 0);
    // Sayaçlar pencereler yerleştikten hemen sonra artar: kısa süre beklenir.
    wait("yeniden yerleşim sayacı", Duration::from_secs(2), || {
        rig.handle().ui_metrics().layout_changes >= 5
    });
    let m = rig.handle().ui_metrics();
    println!("yeniden yerleşim ölçümleri: {m:?}");
    assert_eq!(m.layout_changes, 5, "{m:?}");
    assert_eq!(m.monitor_windows_created, 3, "{m:?}");
    assert_eq!(m.monitor_windows_destroyed, 2, "{m:?}");
    assert!(
        m.gap_max_ms < 1_000,
        "yeniden yerleşim UI'ı takmamalı: {m:?}"
    );

    // Benzetim kaldırıldı: gerçek monitörlere dönülür.
    d.remove();
    let want: Vec<Rect> = real_monitors().iter().map(|m| m.work).collect();
    wait_rects("gerçek monitörlere dönüş", &want);

    // Hiç monitör yok (yalnız benzetimde): hiçbir pencere kalmaz.
    d.set(&[]);
    wait("pencere kaldı", Duration::from_secs(6), || {
        windows().is_empty()
    });
    assert_eq!(rig.handle().stats().windows_closed, 1);
}

/// Tek monitör kipi (P1.E.6B.1) bozulmadı: tek pencere, birincil monitörde;
/// ana monitör değişince onu izler, ikinci monitöre pencere açmaz.
#[test]
fn single_monitor_mode_keeps_one_window_on_the_primary_monitor() {
    let _serial = serial();
    let d = Displays::new("primary");
    let (a, b) = (slice(0, 50), slice(50, 100));
    d.set(&[mon("SIM1", a, 96, true), mon("SIM2", b, 96, false)]);
    let rig = Rig::start_opts("primary", false, false, d.opts(false));
    rig.show(42);
    wait_rects("birincil monitör", &[a]);
    let h = windows()[0].0;
    d.set(&[mon("SIM1", a, 96, false), mon("SIM2", b, 120, true)]);
    wait_rects("yeni birincil monitör", &[b]);
    assert_eq!(windows()[0].0, h, "aynı pencere taşınır");
    assert_eq!(rig.handle().stats().windows_created, 1);
}

/// Kullanıcı pencerelerden birini kapatır: bütün küme kapanır, aynı kısıtlama
/// için yeniden açılmaz; yeni kısıtlama yine her monitörde gösterilir.
#[test]
fn closing_one_window_closes_every_window_of_the_surface() {
    let _serial = serial();
    let d = Displays::new("close");
    let (a, b) = (slice(0, 50), slice(50, 100));
    d.set(&[mon("SIM1", a, 96, true), mon("SIM2", b, 96, false)]);
    let rig = Rig::start_opts("close", false, false, d.opts(true));
    rig.show(42);
    wait_rects("iki pencere", &[a, b]);
    let second = windows()[1].0;
    // SAFETY: kendi penceremize kapatma isteği (kapatma düğmesinin yaptığı).
    unsafe { PostMessageW(second, WM_CLOSE, 0, 0) };
    let t = wait("pencereler kapanmadı", Duration::from_secs(3), || {
        windows().is_empty()
    });
    println!("bir pencere kapatıldı → hepsi kalktı: {t:?}");
    std::thread::sleep(Duration::from_secs(4));
    assert!(windows().is_empty(), "aynı kısıtlama için yeniden açıldı");
    let s = rig.handle().stats();
    assert_eq!((s.windows_created, s.dismissed_by_user), (1, 1), "{s:?}");
    rig.show(43);
    wait_rects("yeni kısıtlama", &[a, b]);
    assert_eq!(rig.handle().stats().windows_created, 2);
}

/// Fail-open bütün pencerelere uygulanır: güvenilir `RESTRICTED` dışındaki her
/// durumda monitörlerin hepsindeki pencere kalkar.
#[test]
fn every_window_is_removed_when_the_trusted_state_is_lost() {
    let _serial = serial();
    let d = Displays::new("open");
    let (a, b, c) = (slice(0, 30), slice(30, 60), slice(60, 100));
    d.set(&[
        mon("SIM1", a, 96, true),
        mon("SIM2", b, 120, false),
        mon("SIM3", c, 144, false),
    ]);
    let rig = Rig::start_opts("open", false, false, d.opts(true));
    let mut id = 300;
    for (name, script) in [
        ("FREE (süre doldu / DEV release)", Script::Free),
        ("DISABLED", Script::Disabled),
        ("UNAVAILABLE", Script::Unavailable),
        ("UNSUPPORTED", Script::Unsupported),
        ("agent / bağlantı kaybı", Script::Disconnected),
        ("bayat anlık görüntü", Script::Stale),
        ("geçersiz yanıt", Script::Invalid),
        (
            "agent yeniden başladı",
            Script::Restricted {
                epoch: "cccccccc",
                id: 1,
            },
        ),
    ] {
        id += 1;
        rig.show(id);
        wait_rects(name, &[a, b, c]);
        let before = windows();
        rig.set(script);
        let t = wait(name, INVISIBLE_DEADLINE, || {
            before
                .iter()
                .all(|(h, _)| !windows().iter().any(|(n, _)| n == h))
        });
        println!("üç monitör, {name} → bütün pencereler kalktı: {t:?}");
        assert!(t < Duration::from_secs(3), "{name}: {t:?}");
        rig.set(Script::Free);
        wait(name, Duration::from_secs(5), || windows().is_empty());
    }
    assert_eq!(rig.handle().terminations(), 0);
    drop(rig);
    assert!(windows().is_empty(), "durdurmadan sonra pencere kaldı");
}

/// UI iş parçacığı takılıyken (birden çok pencere açık) güvenilir durum
/// kaybolursa watchdog aynı eşiklerle karar verir.
#[test]
fn watchdog_covers_every_window_when_the_ui_thread_stalls() {
    let _serial = serial();
    let d = Displays::new("stall");
    let (a, b) = (slice(0, 50), slice(50, 100));
    d.set(&[mon("SIM1", a, 96, true), mon("SIM2", b, 96, false)]);
    let rig = Rig::start_opts("stall", true, false, d.opts(true));
    rig.show(42);
    wait_rects("iki pencere", &[a, b]);
    std::fs::write(&rig.stall, b"stall").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let lost_at = rig.base.elapsed();
    rig.set(Script::Disconnected);
    wait("watchdog karar vermedi", INVISIBLE_DEADLINE, || {
        rig.terminated_at.load(Ordering::SeqCst) != 0
    });
    let decided = Duration::from_millis(rig.terminated_at.load(Ordering::SeqCst) - 1) - lost_at;
    println!("iki pencere, UI takılması: durum kaybı → watchdog kararı: {decided:?}");
    assert!(decided < INVISIBLE_DEADLINE, "{decided:?}");
    assert!(
        decided + Duration::from_secs(1) >= WATCHDOG_TERMINATE_AFTER,
        "watchdog erken davrandı: {decided:?}"
    );
    assert!(rig.visible_at_termination.load(Ordering::SeqCst));
    wait("pencereler kalkmadı", Duration::from_secs(5), || {
        windows().is_empty()
    });
}

/// Yanlış pozitif yok: ekran düzeni art arda değişirken sağlıklı UI döngüsü
/// takılmış sayılmaz (watchdog kararı yok, uzun adım boşluğu yok).
#[test]
fn repeated_layout_changes_do_not_trip_the_watchdog() {
    let _serial = serial();
    let d = Displays::new("churn");
    let whole = slice(0, 100);
    d.set(&[mon("SIM1", whole, 96, true)]);
    let rig = Rig::start_opts("churn", false, false, d.opts(true));
    rig.show(42);
    wait_rects("tek monitör", &[whole]);
    for i in 0..12 {
        let cut = 30 + (i % 4) * 10;
        let (a, b) = (slice(0, cut), slice(cut, 100));
        d.set(&[
            mon("SIM1", a, [96, 120, 144][i as usize % 3], true),
            mon("SIM2", b, 96, false),
        ]);
        wait_rects("iki monitör", &[a, b]);
        d.set(&[mon("SIM1", whole, 96, true)]);
        wait_rects("tek monitör", &[whole]);
    }
    wait("yeniden yerleşim sayacı", Duration::from_secs(2), || {
        rig.handle().ui_metrics().layout_changes >= 24
    });
    let m = rig.handle().ui_metrics();
    println!("24 düzen değişikliği: {m:?}");
    assert_eq!(m.layout_changes, 24, "{m:?}");
    assert_eq!(m.gap_buckets[3] + m.gap_buckets[4], 0, "{m:?}");
    assert!(m.gap_max_ms < 1_000, "{m:?}");
    let s = rig.handle().stats();
    assert_eq!((s.windows_created, s.windows_closed), (1, 0), "{s:?}");
    assert_eq!(rig.handle().terminations(), 0);
    rig.expect_state(SurfaceState::Visible, "beklenen durum");
}
