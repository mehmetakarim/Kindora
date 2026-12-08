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
use windows_session::surface::win32::{
    start_with, SurfaceHandle, WINDOW_CLASS, WINDOW_HEIGHT, WINDOW_WIDTH,
};
use windows_session::surface::{
    Observation, StatusSource, SurfaceOptions, SurfaceState, INVISIBLE_DEADLINE, MAX_PROOF_AGE,
    WATCHDOG_TERMINATE_AFTER,
};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetSystemMetrics, GetWindowLongW, GetWindowRect,
    IsWindowVisible, PostMessageW, GWL_EXSTYLE, GWL_STYLE, SM_CXSCREEN, SM_CYSCREEN, WM_CLOSE,
    WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_MAXIMIZE, WS_POPUP, WS_SYSMENU,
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
}

impl Rig {
    /// `stall_ui` / `stall_query`: takılma dosyası hangi iş parçacığını durdurur.
    fn start(name: &str, stall_ui: bool, stall_query: bool) -> Rig {
        assert!(find_window().is_none(), "önceki testten pencere kalmış");
        let script = Arc::new(Mutex::new(Script::Free));
        let stall =
            std::env::temp_dir().join(format!("kindora-e6a-{}-{name}.stall", std::process::id()));
        let _ = std::fs::remove_file(&stall);
        let opts = SurfaceOptions {
            stall_ui: stall_ui.then(|| stall.clone()),
            stall_query: stall_query.then(|| stall.clone()),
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
